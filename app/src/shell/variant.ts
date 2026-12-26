import type { Findings } from '../shared/findings.gen'

/** The findings of one variant, with their counts. Without a variant: all of them. */
export function onlyVariant(all: Findings, variant: string | undefined): Findings {
  if (variant === undefined) return all
  const findings = all.findings.filter((f) => f.variant === variant)
  const counts = { ...all.counts }
  for (const level of Object.keys(counts) as (keyof typeof counts)[]) counts[level] = findings.filter((f) => f.level === level).length
  return { ...all, findings, counts }
}
