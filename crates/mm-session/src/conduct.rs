//! The thread that calls the engine: when the next instant is worked through, and what a client says in between.
//!
//! There is one loop for every run. `mechmesh run` uses it without a client. **Nothing here can change a recording:** a pause, a step
//! and a speed only decide when [`Engine::step`] is called, and a client is served between two instants.
//!
//! A step by hand works through its instants as fast as possible. While it goes on the phase is `running`. Pause, resume and stop end it early, and
//! then it is answered with the state in which it ended.

use crate::Drive;
use crate::lines::{Answer, Code, Fault, Files, LifeEvent, Limit, Outcome, Outputs, Phase, Reply, Speed, State, Step, True, Watched, cut};
use crate::live::{Live, shorter};
use crate::pace::{Between, Pace};
use crate::watch::Watch;
use mm_contract::{Sink, Value};
use mm_engine::{Engine, Finish, Finished, Life, NotFinished, Progress, RunError};
use mm_types::{Count, Time};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

/// At most ten states in a second.
const BETWEEN_STATES: Duration = Duration::from_millis(100);
/// The longest wait at once. It only keeps the number small: after it the loop looks again.
const LONGEST_WAIT: Duration = Duration::from_secs(3600);
/// The letters of an output that a state shows. The recording has all of them.
const LETTERS_OF_AN_OUTPUT: usize = 4000;

/// What a client can ask of a run.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    State,
    Pause,
    Resume,
    Stop,
    Step(Step),
    Speed(Speed),
    Watch { link: String, limit: Limit },
    Unwatch { link: String },
}

pub(crate) type Asks = Receiver<(Count, Ask)>;

/// The client of a run, and what its states say about the project.
pub(crate) struct Client<'c> {
    pub live: &'c Live,
    pub project: Files,
}

/// How the run begins.
pub(crate) struct Begin {
    pub end: Time,
    pub speed: Speed,
    pub paused: bool,
}

enum Mode {
    Paused,
    Going,
    Stepping { id: Count, until: Until },
}

enum Until {
    /// One more instant.
    Next,
    Moment(Time),
}

/// What is left when the last instant is over. [`Rest::serve`] answers the client from here on.
pub(crate) struct Rest<'c> {
    client: Option<Client<'c>>,
    state: State,
    /// The calls that ended the run or were still going on.
    open: Vec<Count>,
}

struct Run<'c, S: Sink> {
    engine: Engine<S>,
    client: Option<Client<'c>>,
    end: Time,
    mode: Mode,
    pace: Pace,
    last: Time,
    watch: Watch,
    outputs: Outputs,
    lives: Vec<Life>,
    /// Something happened since the last state that the client got.
    changed: bool,
    told: Instant,
    /// When the measured speed was last worked out, where simulated time stood then, and that speed.
    measured: (Instant, f64, f64),
}

/// Works through all instants, until the end, an error, or a client that stops it. A client that is gone (`asks` has no sender left) stops it too.
pub(crate) fn conduct<'c, S: Sink>(engine: Engine<S>, begin: Begin, watch: Watch, asks: &Asks, client: Option<Client<'c>>) -> (Drive<S>, Rest<'c>) {
    let now = Instant::now();
    let mut run = Run {
        engine,
        client,
        end: begin.end,
        mode: Mode::Paused,
        pace: Pace::new(begin.speed),
        last: Time::ZERO,
        watch,
        outputs: BTreeMap::new(),
        lives: vec![],
        changed: false,
        told: now,
        measured: (now, 0.0, 0.0),
    };
    if !begin.paused {
        run.go(now);
    }
    run.tell(now);
    let (how, error, by) = run.all(asks);
    run.finish(how, error, by)
}

impl<'c, S: Sink> Run<'c, S> {
    /// Gives how the run ended, the error, and the call that is still without an answer.
    fn all(&mut self, asks: &Asks) -> (Finish, Option<RunError>, Option<Count>) {
        loop {
            let Some(next) = self.engine.next_time() else { return (Finish::AtEnd, None, None) };
            let now = Instant::now();
            let due = match self.mode {
                Mode::Paused => None,
                Mode::Going => Some(self.pace.wait(now, Between { last: self.last, next })),
                Mode::Stepping { until: Until::Moment(moment), .. } if next > moment => match self.stand() {
                    Ok(()) => continue,
                    Err(e) => return (Finish::AtEnd, Some(e), None),
                },
                Mode::Stepping { .. } => Some(Duration::ZERO),
            };
            let news = self.changed.then(|| BETWEEN_STATES.saturating_sub(now.duration_since(self.told)));
            if news == Some(Duration::ZERO) {
                self.tell(now);
                continue;
            }
            let wait = due.unwrap_or(LONGEST_WAIT).min(news.unwrap_or(LONGEST_WAIT)).min(LONGEST_WAIT);
            let ask = if wait.is_zero() {
                asks.try_recv().map_err(|e| e == TryRecvError::Disconnected)
            } else {
                asks.recv_timeout(wait).map_err(|e| e == RecvTimeoutError::Disconnected)
            };
            match ask {
                Ok((id, Ask::Stop)) => return (Finish::Stopped, None, Some(id)),
                Err(true) => return (Finish::Stopped, None, None),
                Ok((id, ask)) => {
                    if let Err(e) = self.obey(id, ask) {
                        return (Finish::AtEnd, Some(e), Some(id));
                    }
                    continue;
                }
                Err(false) if due == Some(Duration::ZERO) => {}
                // The wait is over. The clock says whether the instant is due now
                Err(false) => continue,
            }
            if let Err(e) = self.instant() {
                return (Finish::AtEnd, Some(e), None);
            }
        }
    }

    fn instant(&mut self) -> Result<(), RunError> {
        match self.engine.step() {
            Ok(progress) => {
                let (t, happened) = (progress.time, progress.happened);
                self.note(progress);
                self.watch.look(t, happened, &self.engine);
                if let Some(next) = self.watch.next_fixed(t) {
                    self.engine.look_at(&[next]);
                }
            }
            Err(stopped) => {
                self.note(stopped.progress);
                return Err(stopped.error);
            }
        }
        // At the end of the run the loop finds out by itself
        if matches!(self.mode, Mode::Stepping { until: Until::Next, .. }) && self.engine.next_time().is_some() { self.stand() } else { Ok(()) }
    }

    /// Everything that a client sees of an instant, but the records: those it gets as they are written.
    fn note(&mut self, progress: Progress) {
        self.last = progress.time;
        self.watch.note(&progress);
        self.changed = self.client.is_some();
        if let Some(client) = &self.client {
            for (part, outputs) in progress.outputs {
                let known = self.outputs.entry(part).or_default();
                known.extend(outputs.into_iter().map(|(name, value)| (name, shown(value))));
            }
            for life in &progress.lives {
                let record = &life.record;
                client.live.life(LifeEvent { part: record.name.clone(), time: record.time, what: record.what.clone(), text: shorter(&life.text) });
            }
        }
        self.lives.extend(progress.lives);
    }

    fn between(&self) -> Between {
        Between { last: self.last, next: self.engine.next_time().unwrap_or(self.last) }
    }

    fn go(&mut self, now: Instant) {
        if !matches!(self.mode, Mode::Going) {
            self.pace.go(now, self.between());
            self.end_step(Mode::Going);
            self.measure_from(now);
        }
    }

    /// Time stands still, and the recording is safe up to here.
    fn stand(&mut self) -> Result<(), RunError> {
        if matches!(self.mode, Mode::Paused) {
            return Ok(());
        }
        self.pace.stand(Instant::now(), self.between());
        self.engine.flush()?;
        self.end_step(Mode::Paused);
        Ok(())
    }

    /// Another mode. A step that was going on is over, and its call gets its answer.
    fn end_step(&mut self, mode: Mode) {
        if let Mode::Stepping { id, .. } = std::mem::replace(&mut self.mode, mode) {
            self.answer_state(id);
        }
    }

    fn obey(&mut self, id: Count, ask: Ask) -> Result<(), RunError> {
        let now = Instant::now();
        match ask {
            Ask::State | Ask::Stop => {}
            Ask::Pause => self.stand()?,
            Ask::Resume => self.go(now),
            Ask::Speed(speed) => {
                self.pace.set(speed, now, self.between());
                self.measure_from(now);
            }
            Ask::Step(step) => {
                if matches!(self.mode, Mode::Paused) {
                    let until = match step {
                        Step::Instant(True) => Until::Next,
                        Step::ToNs(moment) => Until::Moment(moment),
                    };
                    self.measure_from(now);
                    self.mode = Mode::Stepping { id, until };
                    // One instant cannot be interrupted, so it is worked through before anybody asks for something else
                    if step == Step::Instant(True) {
                        self.instant()?;
                    }
                } else {
                    self.answer(Answer::Error(Some(id), not_paused()));
                }
                return Ok(());
            }
            Ask::Watch { .. } | Ask::Unwatch { .. } => {
                if let Some(client) = &self.client {
                    client.live.answer(watching(client.live, id, ask));
                }
                return Ok(());
            }
        }
        self.answer_state(id);
        Ok(())
    }

    fn answer(&self, answer: Answer) {
        if let Some(client) = &self.client {
            client.live.answer(answer);
        }
    }

    fn answer_state(&self, id: Count) {
        if self.client.is_some() {
            self.answer(Answer::Ok(id, Reply::State(Box::new(self.state()))));
        }
    }

    // ---- what a state says ---------------------------------------------------------------------------------------------------

    /// Where simulated time stands. While a step goes on: at the last instant.
    fn position(&self, now: Instant) -> f64 {
        if matches!(self.mode, Mode::Going) { self.pace.position(now, self.between()) } else { self.last.ns() as f64 }
    }

    fn measure_from(&mut self, now: Instant) {
        self.measured = (now, self.position(now), 0.0);
    }

    fn tell(&mut self, now: Instant) {
        let position = self.position(now);
        let passed = now.duration_since(self.measured.0).as_nanos() as f64;
        if passed > 0.0 {
            self.measured = (now, position, ((position - self.measured.1) / passed).max(0.0));
        }
        (self.told, self.changed) = (now, false);
        if let Some(client) = &self.client {
            client.live.state(self.state());
        }
    }

    fn state(&self) -> State {
        let moves = !matches!(self.mode, Mode::Paused);
        State {
            project: self.client.as_ref().map(|c| c.project.clone()).unwrap_or_default(),
            phase: if moves { Phase::Running } else { Phase::Paused },
            time: self.last,
            end: Some(self.end),
            speed: self.pace.speed(),
            real_speed: if moves { self.measured.2 } else { 0.0 },
            links: self.watch.link_states(&self.engine),
            parts: self.watch.part_states(&self.engine),
            unplugged: self.watch.unplugged().clone(),
            bodies: BTreeMap::new(),
            outputs: self.outputs.clone(),
        }
    }

    fn finish(mut self, how: Finish, error: Option<RunError>, by: Option<Count>) -> (Drive<S>, Rest<'c>) {
        let open = match self.mode {
            Mode::Stepping { id, .. } => Some(id),
            _ => None,
        };
        self.mode = Mode::Paused;
        let state = self.state();
        let Run { engine, client, watch, lives, .. } = self;
        let seen = watch.finish(&engine);
        let driven = match engine.finish_with(how, seen.records()) {
            Ok(Finished { summary, sink, .. }) => Drive { lives, error, summary: Some(summary), sink, seen },
            // The error of the instant says more than the one of the end, which follows from it
            Err(NotFinished { error: last, sink, .. }) => Drive { lives, error: error.or(Some(last)), summary: None, sink, seen },
        };
        (driven, Rest { client, state, open: open.into_iter().chain(by.filter(|by| Some(*by) != open)).collect() })
    }
}

impl<'c> Rest<'c> {
    /// For a run that broke off by a fault in this program.
    pub fn without_a_run(live: &'c Live, state: State) -> Rest<'c> {
        let client = Client { live, project: Files::new() };
        Rest { client: Some(client), state, open: vec![] }
    }

    /// Tells the client how the run ended and answers until nobody asks any more.
    pub fn serve(mut self, outcome: Outcome, asks: &Asks) {
        let Some(client) = self.client else { return };
        let live = client.live;
        self.state.phase = Phase::Ended(outcome);
        live.state(self.state.clone());
        for id in self.open {
            live.answer(Answer::Ok(id, Reply::State(Box::new(self.state.clone()))));
        }
        for (id, ask) in asks {
            let answer = match ask {
                Ask::Step(_) => Answer::Error(Some(id), not_paused()),
                Ask::Watch { .. } | Ask::Unwatch { .. } => watching(live, id, ask),
                Ask::State | Ask::Pause | Ask::Resume | Ask::Stop | Ask::Speed(_) => {
                    if let Ask::Speed(speed) = ask {
                        self.state.speed = speed;
                    }
                    Answer::Ok(id, Reply::State(Box::new(self.state.clone())))
                }
            };
            live.answer(answer);
        }
    }
}

fn not_paused() -> Fault {
    Fault::new(Code::NotPaused, "A step is possible only while the run is paused.")
}

fn watching(live: &Live, id: Count, ask: Ask) -> Answer {
    let (done, link) = match ask {
        Ask::Watch { link, limit } => (live.watch(&link, limit).map(|records| Reply::Watched(Watched { records })), link),
        Ask::Unwatch { link } => (live.unwatch(&link).then_some(Reply::Nothing {}), link),
        _ => return Answer::Ok(id, Reply::Nothing {}),
    };
    match done {
        Some(reply) => Answer::Ok(id, reply),
        None => Answer::Error(Some(id), Fault::new(Code::NoSuchLink, format!("There is no link {} in this run.", cut(&link, 200)))),
    }
}

fn shown(value: Value) -> Value {
    match value {
        Value::Text(text) => Value::Text(cut(&text, LETTERS_OF_AN_OUTPUT)),
        other => other,
    }
}
