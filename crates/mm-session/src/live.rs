//! What waits for the client, and the thread that writes it.
//!
//! **The run never waits for a client.** It puts what happened into this place and goes on. The lock is held only to move something in or
//! out, never while a line is written. Of every kind only so much waits, and what is left out is counted:
//!
//! | Kind | What waits |
//! |---|---|
//! | Answers | All. No further call is read while [`MOST_ANSWERS`] of them wait: see [`Live::room`] |
//! | `life` | All: each part goes only once |
//! | `text` | The newest [`MOST_TEXTS`], at most [`MOST_BYTES`] |
//! | `traffic` | For each watched link the newest records: as many as the client allows in one second, at most [`MOST_BYTES`] |
//! | `state` | Only the newest one |
//!
//! The oldest is left out first. So the count of what was left out always belongs before the records and the texts of the same event.

use crate::lines::{Answer, Event, EventLine, LifeEvent, Limit, LinkRecord, Phase, Reply, State, TextEvent, Traffic, write_line};
use mm_contract::{Item, Record, Sink, SinkError};
use mm_types::{Count, Time};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many records `watch_link` gives at once.
pub(crate) const LAST_RECORDS: usize = 200;
const MOST_ANSWERS: usize = 100;
const MOST_TEXTS: usize = 100;
/// So that no line comes near 16 MiB, at which the app gives up. The number is a choice, like all of this file.
const MOST_BYTES: usize = 4 * 1024 * 1024;
/// Between two events of one kind: at most ten in a second.
const BETWEEN: Duration = Duration::from_millis(100);
const SECOND: Duration = Duration::from_secs(1);

/// The newest things of one kind.
struct Newest<T> {
    all: VecDeque<(T, usize)>,
    bytes: usize,
}

impl<T> Default for Newest<T> {
    fn default() -> Newest<T> {
        Newest { all: VecDeque::new(), bytes: 0 }
    }
}

impl<T> Newest<T> {
    /// Adds one and lets the oldest go until the rest is small enough. Gives the number of those that went.
    fn push(&mut self, one: T, size: usize, most: usize) -> u64 {
        self.all.push_back((one, size));
        self.bytes += size;
        let mut gone = 0;
        while self.all.len() > most || self.bytes > MOST_BYTES {
            gone += u64::from(self.pop().is_some());
        }
        gone
    }

    fn pop(&mut self) -> Option<T> {
        let (one, size) = self.all.pop_front()?;
        self.bytes -= size;
        Some(one)
    }
}

/// A link that the client watches.
struct Watch {
    limit: Limit,
    waits: Newest<LinkRecord>,
    skipped: u64,
    /// The events of the last second: when, and how many records.
    given: VecDeque<(Instant, usize)>,
}

impl Watch {
    fn most(&self) -> usize {
        self.limit.get() as usize
    }

    /// When the next event can go out. None: there is nothing to say.
    fn due(&mut self, now: Instant) -> Option<Instant> {
        if self.waits.all.is_empty() && self.skipped == 0 {
            return None;
        }
        while self.given.front().is_some_and(|(at, _)| now.duration_since(*at) >= SECOND) {
            self.given.pop_front();
        }
        let last = self.given.back().map_or(now, |(at, _)| *at + BETWEEN);
        // Without room for one more record: when the oldest event is a second ago
        let full = !self.waits.all.is_empty() && self.room() == 0;
        let room = self.given.front().filter(|_| full).map_or(now, |(at, _)| *at + SECOND);
        Some(last.max(room))
    }

    fn room(&self) -> usize {
        self.most().saturating_sub(self.given.iter().map(|(_, n)| n).sum())
    }

    /// The oldest of what waits. While more comes than may go out, each event takes half of the room that is left, so that the client sees
    /// something all the time and not everything at the beginning of a second.
    fn take(&mut self, now: Instant, link: &str, all: bool) -> Traffic {
        let room = self.room();
        if all {
            while self.waits.all.len() > room {
                self.skipped += u64::from(self.waits.pop().is_some());
            }
        }
        let take = if all { room } else { room.div_ceil(2) };
        let records: Vec<_> = std::iter::from_fn(|| self.waits.pop()).take(take).collect();
        self.given.push_back((now, records.len()));
        Traffic { link: link.into(), records, skipped: count(std::mem::take(&mut self.skipped)) }
    }
}

struct LinkNow {
    last: Newest<LinkRecord>,
    watch: Option<Watch>,
}

#[derive(Default)]
struct Waiting {
    answers: VecDeque<Answer>,
    lives: VecDeque<LifeEvent>,
    texts: Newest<TextEvent>,
    texts_skipped: u64,
    links: BTreeMap<String, LinkNow>,
    state: Option<State>,
    state_given: Option<Instant>,
    /// Nothing new comes. What waits goes out at once, and then the writer ends.
    closing: bool,
}

fn count(n: u64) -> Count {
    Count::new(n).unwrap_or(Count::MAX)
}

#[derive(Default)]
pub(crate) struct Live {
    waiting: Mutex<Waiting>,
    /// Something was put in.
    news: Condvar,
    /// Answers were taken out.
    room: Condvar,
}

enum Out {
    Answer(Box<Answer>),
    Event(Event),
}

impl Live {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, change: impl FnOnce(&mut Waiting)) {
        change(&mut self.lock());
        self.news.notify_all();
    }

    /// A new run with these links. Nothing of an older one goes out any more, but every answer does.
    pub fn begin(&self, links: impl IntoIterator<Item = String>) {
        let links = links.into_iter().map(|name| (name, LinkNow { last: Newest::default(), watch: None })).collect();
        self.put(|w| *w = Waiting { answers: std::mem::take(&mut w.answers), state_given: w.state_given, closing: w.closing, links, ..Waiting::default() });
    }

    /// The state in an answer is newer than one that still waits. The end of the run is told in any case: a client may wait for that event.
    pub fn answer(&self, answer: Answer) {
        self.put(|w| {
            if let Answer::Ok(_, Reply::State(_)) = answer {
                w.state = w.state.take().filter(|state| matches!(state.phase, Phase::Ended(_)));
            }
            w.answers.push_back(answer);
        });
    }

    pub fn state(&self, state: State) {
        self.put(|w| w.state = Some(state));
    }

    pub fn life(&self, life: LifeEvent) {
        self.put(|w| w.lives.push_back(life));
    }

    /// A line of the recording that was written.
    pub fn record(&self, record: &Record) {
        let (link, record, size) = match record {
            Record::Tx(tx) => (&tx.link, LinkRecord::Tx(tx.clone()), size_of(&tx.item) + 100 * tx.legs.len()),
            Record::Rx(rx) => (&rx.link, LinkRecord::Rx(rx.clone()), 11 * rx.lost.len()),
            Record::Part(part) if !part.text.is_empty() => return self.texts(&part.name, part.time, &part.text),
            _ => return,
        };
        let size = 300 + size + 2 * link.len();
        self.put(|w| {
            let Some(link) = w.links.get_mut(link) else { return };
            if let Some(watch) = &mut link.watch {
                watch.skipped += watch.waits.push(record.clone(), size, watch.limit.get() as usize);
            }
            link.last.push(record, size, LAST_RECORDS);
        });
    }

    fn texts(&self, part: &str, time: Time, texts: &[String]) {
        self.put(|w| {
            for text in texts {
                let text = shorter(text);
                let size = 100 + part.len() + text.len();
                w.texts_skipped += w.texts.push(TextEvent { part: part.into(), time, text, skipped: Count::ZERO }, size, MOST_TEXTS);
            }
        });
    }

    /// Begins to watch a link, also one that is watched already. The answer holds its last records, and the events go on from there. None:
    /// there is no such link.
    pub fn watch(&self, link: &str, limit: Limit) -> Option<Vec<LinkRecord>> {
        let mut w = self.lock();
        let link = w.links.get_mut(link)?;
        // The limit counts across both, or a client could get around its own
        let given = link.watch.take().map(|old| old.given).unwrap_or_default();
        link.watch = Some(Watch { limit, waits: Newest::default(), skipped: 0, given });
        Some(link.last.all.iter().map(|(record, _)| record.clone()).collect())
    }

    /// `false`: there is no such link.
    pub fn unwatch(&self, link: &str) -> bool {
        self.lock().links.get_mut(link).map(|link| link.watch = None).is_some()
    }

    /// Waits until the client has taken its answers. Whoever reads calls waits here before each one, so a client that only asks
    /// and never reads fills no memory. `false`: nobody writes any more.
    pub fn room(&self) -> bool {
        let w = self.room.wait_while(self.lock(), |w| w.answers.len() >= MOST_ANSWERS && !w.closing).unwrap_or_else(PoisonError::into_inner);
        !w.closing
    }

    pub fn close(&self) {
        self.put(|w| w.closing = true);
        self.room.notify_all();
    }

    /// Writes until [`Live::close`], or until the client is gone.
    pub fn write_to(&self, mut to: impl Write) -> io::Result<()> {
        while let Some(out) = self.next() {
            let line = match out {
                Out::Answer(answer) => write_line(&answer),
                Out::Event(event) => write_line(&EventLine { event }),
            };
            to.write_all(&line?)?;
            to.flush()?;
        }
        Ok(())
    }

    /// Waits for the next thing to write.
    fn next(&self) -> Option<Out> {
        let mut w = self.lock();
        loop {
            let now = Instant::now();
            match w.take(now) {
                Ok(out) => {
                    if matches!(out, Out::Answer(_)) {
                        self.room.notify_all();
                    }
                    return Some(out);
                }
                Err(None) if w.closing => return None,
                Err(None) => w = self.news.wait(w).unwrap_or_else(PoisonError::into_inner),
                Err(Some(due)) => w = self.news.wait_timeout(w, due.saturating_duration_since(now)).unwrap_or_else(PoisonError::into_inner).0,
            }
        }
    }
}

impl Waiting {
    /// What goes out now, or when something will. The answers go first, the state last.
    fn take(&mut self, now: Instant) -> Result<Out, Option<Instant>> {
        if let Some(answer) = self.answers.pop_front() {
            return Ok(Out::Answer(Box::new(answer)));
        }
        if let Some(life) = self.lives.pop_front() {
            return Ok(Out::Event(Event::Life(life)));
        }
        if let Some(mut text) = self.texts.pop() {
            text.skipped = count(std::mem::take(&mut self.texts_skipped));
            return Ok(Out::Event(Event::Text(text)));
        }
        let mut next: Option<Instant> = None;
        for (name, link) in &mut self.links {
            let Some(watch) = &mut link.watch else { continue };
            let Some(due) = watch.due(now) else { continue };
            if due <= now || self.closing {
                return Ok(Out::Event(Event::Traffic(watch.take(now, name, self.closing))));
            }
            next = Some(next.map_or(due, |n| n.min(due)));
        }
        if self.state.is_some() {
            let due = self.state_given.map_or(now, |at| at + BETWEEN);
            if due <= now || self.closing {
                self.state_given = Some(now);
                if let Some(state) = self.state.take() {
                    return Ok(Out::Event(Event::State(Box::new(state))));
                }
            }
            next = Some(next.map_or(due, |n| n.min(due)));
        }
        Err(next)
    }
}

/// About as many bytes as the item takes in a line.
fn size_of(item: &Item) -> usize {
    match item {
        Item::Bytes(bytes) => 200 + 2 * bytes.data.len(),
        // A kind that this file does not know yet: `mm-contract` makes every reader say so
        _ => 1000,
    }
}

/// A text for one line. A longer one is cut, and the text says so.
pub(crate) fn shorter(text: &str) -> String {
    const LETTERS: usize = 200_000;
    crate::lines::cut(text, LETTERS)
}

/// Hands every record that was written to the client's place, and changes none.
pub(crate) struct Seen {
    pub to: Box<dyn Sink>,
    pub live: Arc<Live>,
}

impl Sink for Seen {
    fn put(&mut self, record: &Record) -> Result<(), SinkError> {
        self.to.put(record)?;
        self.live.record(record);
        Ok(())
    }
    fn flush(&mut self) -> Result<(), SinkError> {
        self.to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::{CrashKind, LifeKind, RxRecord};

    fn rx(n: u64) -> Record {
        Record::Rx(RxRecord::new(Time::new(n).unwrap(), "a", Count::ZERO, mm_contract::PortName::new("p", "uart").unwrap(), vec![]))
    }
    fn state(time: u64) -> State {
        let text = format!(r#"{{"project":{{}},"phase":"running","time_ns":{time},"speed":1,"real_speed":0,"links":{{}},"outputs":{{}}}}"#);
        serde_json::from_str(&text).unwrap()
    }
    fn live(limit: u32) -> Live {
        let live = Live::default();
        live.begin(["a".to_string(), "b".to_string()]);
        assert_eq!(live.watch("a", Limit::try_from(limit).unwrap()).map(|r| r.len()), Some(0));
        live
    }

    /// The control for this test: without its limits this place grows as long as nobody reads.
    #[test]
    fn a_client_that_does_not_read_fills_no_memory() {
        let live = live(1000);
        let texts = |n: u64| live.texts("p", Time::new(n).unwrap(), &["x".repeat(100_000)]);
        for n in 0..50_000 {
            live.record(&rx(n));
            live.state(state(n));
            if n % 100 == 0 {
                texts(n);
            }
        }
        {
            let w = live.lock();
            let link = &w.links["a"];
            let watch = link.watch.as_ref().unwrap();
            assert_eq!((watch.waits.all.len(), watch.skipped, link.last.all.len()), (1000, 49_000, LAST_RECORDS));
            assert!(w.texts.bytes <= MOST_BYTES && w.texts.all.len() as u64 + w.texts_skipped == 500, "{} bytes", w.texts.bytes);
        }
        live.close();
        let mut out = vec![];
        live.write_to(&mut out).unwrap();
        let lines: Vec<EventLine> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let (mut shown, mut skipped, mut states) = (0, 0, vec![]);
        for line in lines {
            match line.event {
                Event::Traffic(t) => (shown, skipped) = (shown + t.records.len() as u64, skipped + t.skipped.get()),
                Event::State(s) => states.push(s.time.ns()),
                _ => {}
            }
        }
        assert_eq!((shown + skipped, states), (50_000, vec![49_999]));
    }

    #[test]
    fn at_most_the_limit_in_any_second_and_ten_events() {
        let live = live(30);
        let mut now = Instant::now();
        let (mut events, mut n) = (vec![], 0);
        // Five seconds in steps of 5 ms, with 400 records a second
        for _ in 0..1000 {
            now += Duration::from_millis(5);
            live.record(&rx(n));
            live.record(&rx(n + 1));
            n += 2;
            while let Ok(out) = live.lock().take(now) {
                let Out::Event(Event::Traffic(t)) = out else { panic!() };
                events.push((now, t.records.len(), t.skipped.get()));
            }
        }
        for (from, ..) in &events {
            let second = events.iter().filter(|(at, ..)| at >= from && at.duration_since(*from) < SECOND);
            let (count, records) = second.fold((0, 0), |(count, sum), (_, records, _)| (count + 1, sum + records));
            assert!(count <= 10 && records <= 30, "{count} events with {records} records");
        }
        let shown: usize = events.iter().map(|(_, n, _)| n).sum();
        assert!((120..=180).contains(&shown), "{shown} of 2000");
        assert!(events.windows(2).all(|e| e[1].0.duration_since(e[0].0) <= Duration::from_millis(1100)), "it goes on all the time");
    }

    /// Whoever begins to watch gets the last records, and the events begin after them.
    #[test]
    fn nothing_lies_between_the_last_records_and_the_first_event() {
        let live = live(1000);
        (0..500).for_each(|n| live.record(&rx(n)));
        let id = |record: &LinkRecord| match record {
            LinkRecord::Rx(rx) => rx.time.ns(),
            LinkRecord::Tx(_) => panic!(),
        };
        let last = live.watch("a", Limit::try_from(7).unwrap()).unwrap();
        assert_eq!(last.iter().map(id).collect::<Vec<_>>(), (300..500).collect::<Vec<_>>());
        live.record(&rx(500));
        let Ok(Out::Event(Event::Traffic(t))) = live.lock().take(Instant::now()) else { panic!() };
        assert_eq!((t.records.iter().map(id).collect::<Vec<_>>(), t.skipped), (vec![500], Count::ZERO));
        assert!(live.unwatch("a") && !live.unwatch("c") && live.watch("c", Limit::try_from(7).unwrap()).is_none());
        live.record(&rx(501));
        assert!(live.lock().take(Instant::now()).is_err(), "nobody watches any more");
    }

    #[test]
    fn answers_first_and_an_older_state_never_after_a_newer_one() {
        let live = live(5);
        live.state(state(1));
        live.life(LifeEvent { part: "p".into(), time: Time::ZERO, what: LifeKind::Crashed(CrashKind::Ended), text: String::new() });
        live.answer(Answer::Ok(Count::ZERO, Reply::State(Box::new(state(2)))));
        let mut w = live.lock();
        let now = Instant::now();
        assert!(matches!(w.take(now), Ok(Out::Answer(_))) && matches!(w.take(now), Ok(Out::Event(Event::Life(_)))));
        assert!(matches!(w.take(now), Err(None)), "the state of 1 is older than the answer");
        w.state = Some(state(3));
        assert!(matches!(w.take(now), Ok(Out::Event(Event::State(_)))));
        w.state = Some(state(4));
        assert!(matches!(w.take(now), Err(Some(due)) if due == now + BETWEEN));
    }

    /// A client that asks and never reads: whoever reads its calls waits.
    #[test]
    fn no_call_is_read_while_a_hundred_answers_wait() {
        let live = Arc::new(live(5));
        (0..MOST_ANSWERS).for_each(|_| live.answer(Answer::Ok(Count::ZERO, Reply::Nothing {})));
        let (done, is_done) = std::sync::mpsc::channel();
        let place = live.clone();
        std::thread::spawn(move || done.send(place.room()));
        assert!(is_done.recv_timeout(Duration::from_millis(100)).is_err());
        assert!(live.next().is_some());
        assert_eq!(is_done.recv(), Ok(true));
        live.close();
        assert!(!live.room());
    }
}
