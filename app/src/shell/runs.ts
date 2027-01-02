import type { Acted, Event, StartCall, State, Trust } from '../shared/control.gen'
import { newest, type ActWish, type Entry, type LinkRecord, type RunSource, type RunUpdate, type RunWish, type Started } from '../shared/run'
import { atMost } from './happened'
import { Offer } from './offer'
import { EngineClient, ENGINE_LIMITS, form, type engineCommand, type EngineLimits } from './engine-client'
import { resultsOf } from './results'

/** How many records of a link in one second the engine is asked for. */
const WATCH = 200
/** What waits for the page at most. The page asks ten times in a second; a page that is slow gets less, not later. */
const WAITING = { records: 200, letters: 400_000, texts: 100, lives: 200, happened: 200, text: 2_000 }
const PACE = 100

const START = form('control_StartCall')
const SPEED = form('control_Speed')

/** The things around a run that need the window or the disk. */
export interface RunTools {
  /** How to start an engine for this folder. Throws a sentence if there is none. */
  command(folder: string): ReturnType<typeof engineCommand>
  /** Shows what would start and asks. Only a click of the person on "Run" is a yes. */
  trust(trust: Trust): Promise<boolean>
  /** A new folder for a recording. */
  out(): Promise<string>
  changed(folder: string, ranWith: State['project']): Promise<boolean>
}

const short = (text: string) => (text.length <= WAITING.text ? text : `${text.slice(0, WAITING.text)}… (${text.length - WAITING.text} more letters)`)

/** The run of the open project: at most one engine at a time. All that the page can cause goes through here. */
export class Runs implements RunSource {
  private folder: string | null = null
  private isExample = false
  private client: EngineClient | null = null
  private readonly leaving = new Set<Promise<void>>()
  private starting = false
  private run = 0
  private ranWith: State['project'] | null = null
  private link: string | null = null
  /** What the engine of this run has offered to do. */
  private offer: Offer | null = null

  private news: RunUpdate = this.nothing()
  private isNews = false
  private given = 0
  private asking: ((u: RunUpdate | null) => void) | null = null
  private timer: NodeJS.Timeout | null = null

  constructor(
    private readonly tools: RunTools,
    private readonly limits: EngineLimits = ENGINE_LIMITS,
  ) {}

  /** The shell has opened a project. null: a prepared example, which cannot run. Another folder ends the run. */
  async opened(folder: string | null) {
    this.isExample = folder === null
    if (folder !== null && folder === this.folder) return
    this.folder = folder
    await this.end()
  }

  async start(wish: RunWish): Promise<Started | null> {
    const { folder } = this
    if (folder === null) throw new Error(this.isExample ? 'This is a prepared example. It cannot run.' : 'Open a project first.')
    if (!START(wish) || 'out' in wish) throw new Error('This run cannot be started: its wishes do not have the right form.')
    if (this.starting) throw new Error('A run is being started already.')
    this.starting = true
    try {
      return await this.begin(folder, wish)
    } finally {
      this.starting = false
    }
  }

  private async begin(folder: string, wish: RunWish): Promise<Started | null> {
    await this.end()
    const run = ++this.run
    const client = new EngineClient(this.tools.command(folder), {
      event: (e) => {
        if (this.client === client) this.take(e)
      },
      gone: (why) => {
        if (this.client !== client) return
        this.news.gone = why
        this.tell()
      },
    }, this.limits)
    this.client = client
    this.ranWith = null
    this.offer = null
    this.news = this.nothing()
    try {
      const hello = await client.call('hello', { version: 0 })
      if (hello.control !== 0) throw new Error(`The mechmesh program speaks version ${hello.control} of the control interface, but this app speaks version 0.`)
      const { scenario } = wish
      // Before the question about trust: nobody is asked for leave to run something that is not there.
      if (scenario !== undefined && !hello.scenarios.some((s) => s.name === scenario)) throw new Error(`There is no scenario ${short(scenario)}.`)
      const { trust } = hello
      if (trust.state === 'needed') {
        if (trust.ask === undefined) throw new Error('The engine asks for leave to run code, but it does not say for what.')
        const yes = await this.tools.trust(trust)
        // The project may have been closed while the question stood there. Then the answer counts for nothing.
        if (this.client !== client) throw new Error('The run was ended.')
        if (!yes) {
          await this.end()
          return null
        }
        await client.call('trust', { ask: trust.ask })
      }
      const out = await this.tools.out()
      if (this.client !== client) throw new Error('The run was ended.')
      const started = await client.call('start', { ...wish, out } as StartCall)
      return { run, out, moves: 'paths' in started ? JSON.stringify(started) : null }
    } catch (e) {
      if (this.client === client) await this.end()
      throw e
    }
  }

  pause = () => this.ask('pause', {})
  resume = () => this.ask('resume', {})
  stop = () => this.ask('stop', {})
  step = () => this.ask('step', { instant: true })

  async speed(speed: RunWish['speed']): Promise<State> {
    if (!SPEED(speed)) throw new Error('The speed must be a number from 0.0001 to 1000, or as fast as possible.')
    return this.ask('speed', { speed })
  }

  async watch(link: string): Promise<Entry[]> {
    if (typeof link !== 'string') throw new Error('The name of a link is needed.')
    await this.unwatch()
    const client = this.running()
    this.link = link
    try {
      const { records } = await client.call('watch_link', { link, limit: WATCH })
      return newest(records, WAITING.records, WAITING.letters)
    } catch (e) {
      if (this.link === link) this.link = null
      throw e
    }
  }

  async unwatch(): Promise<null> {
    const { link } = this
    this.link = null
    this.news.traffic = null
    if (link !== null) await this.client?.call('unwatch_link', { link })
    return null
  }

  async actions(run: number): Promise<string> {
    const client = this.shown(run)
    const actions = await client.call('actions', {})
    if (this.client === client) this.offer = new Offer(actions)
    return JSON.stringify(actions)
  }

  async act(run: number, wish: ActWish): Promise<Acted> {
    const client = this.shown(run)
    if (this.offer === null) throw new Error('The engine has not said yet what can be done.')
    return client.call('act', this.offer.eventFor(wish))
  }

  async results(run: number): Promise<string> {
    return resultsOf(this.shown(run))
  }

  next(): Promise<RunUpdate | null> {
    this.asking?.(null)
    return new Promise((answer) => {
      this.asking = answer
      this.tell(false)
    })
  }

  async end(): Promise<null> {
    const { client } = this
    this.client = null
    this.link = null
    this.isNews = false
    if (client) {
      const gone = client.close().then(() => {
        this.leaving.delete(gone)
      })
      this.leaving.add(gone)
    }
    // Also those that an earlier call has ended: whoever waits here may quit the app next.
    await Promise.all(this.leaving)
    return null
  }

  async changed(): Promise<boolean> {
    return this.folder !== null && this.ranWith !== null && (await this.tools.changed(this.folder, this.ranWith))
  }

  /** An engine is there, or is on its way out. */
  get busy() {
    return this.client !== null || this.leaving.size > 0
  }

  private running(): EngineClient {
    if (this.client === null || this.starting) throw new Error('There is no run. Press Run first.')
    return this.client
  }

  /** The engine, if this is its run. What the page shows can be older than what runs now. */
  private shown(run: unknown): EngineClient {
    const client = this.running()
    if (run !== this.run) throw new Error('This belongs to another run than the one that is open now. Nothing was done.')
    return client
  }

  private async ask(name: 'pause' | 'resume' | 'stop' | 'step' | 'speed', parameters: object): Promise<State> {
    return this.running().call(name, parameters as never)
  }

  private nothing(): RunUpdate {
    return { run: this.run, state: null, traffic: null, lives: [], happened: [], happened_left_out: 0, texts: [], texts_left_out: 0, gone: null }
  }

  /** One event of the engine. It waits here until the page asks, and what is too much is counted. */
  private take(event: Event['event']) {
    const { news } = this
    if ('state' in event) {
      news.state = event.state
      this.ranWith = event.state.project
    } else if ('traffic' in event) {
      const { link, records, skipped } = event.traffic
      if (link !== this.link) return
      const entries: (LinkRecord | { left_out: number })[] = [...(news.traffic?.entries ?? []), { left_out: skipped }, ...records]
      news.traffic = { link, entries: newest(entries, WAITING.records, WAITING.letters) }
    } else if ('life' in event) {
      if (news.lives.length < WAITING.lives) news.lives.push({ ...event.life, text: short(event.life.text) })
    } else if ('text' in event) {
      news.texts.push({ ...event.text, text: short(event.text.text) })
      news.texts_left_out += event.text.skipped
      if (news.texts.length > WAITING.texts) {
        news.texts.shift()
        news.texts_left_out += 1
      }
    } else {
      news.happened = news.happened.concat(event.happened.events)
      news.happened_left_out += event.happened.skipped
      if (news.happened.length > 10 * WAITING.happened) this.thin() // else a page that is slow would let them pile up
    }
    this.tell()
  }

  private thin() {
    const { kept, left } = atMost(this.news.happened, WAITING.happened)
    this.news.happened = kept
    this.news.happened_left_out += left
  }

  /** Gives the news to the page, if there is any, if it asked, and if the last time was long enough ago. */
  private tell(isNews = true) {
    this.isNews ||= isNews
    if (!this.isNews || this.asking === null || this.timer !== null) return
    this.timer = setTimeout(() => {
      this.timer = null
      if (!this.isNews || this.asking === null) return
      this.thin()
      const { asking, news } = this
      this.asking = null
      this.isNews = false
      this.news = this.nothing()
      this.given = Date.now()
      asking(news)
    }, Math.max(0, this.given + PACE - Date.now()))
  }
}
