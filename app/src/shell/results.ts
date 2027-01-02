import type { EngineClient } from './engine-client'

/**
 * What came of a run, as one text. It stands in a file of its own because its call has the same name as a kind of item
 * that can travel on a link, and the run view may name none of those (tests/unit/draw-names.test.ts).
 */
export const resultsOf = async (engine: EngineClient): Promise<string> => JSON.stringify(await engine.call('report', {}))
