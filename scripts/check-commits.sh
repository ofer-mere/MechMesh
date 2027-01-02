#!/usr/bin/env bash
# Fails when a commit in the range names an AI tool as its author or co-author.
# The rule is in CLAUDE.md and CONTRIBUTING.md: a commit is authored by the person who makes it.
#   bash scripts/check-commits.sh <base>..<head>
set -eu
range="${1:?usage: check-commits.sh <base>..<head>}"
tools='claude|anthropic|copilot|openai|chatgpt|codex|cursor|gemini|devin|aider|codeium|windsurf'
bad=0
for c in $(git rev-list "$range"); do
  who=$(git show -s --format='%an <%ae> %cn <%ce>' "$c")
  text=$(git show -s --format='%B' "$c")
  if printf '%s\n' "$who" | grep -qiE "$tools"; then
    echo "$(git show -s --format='%h %s' "$c"): the author or committer is an AI tool"; bad=1
  fi
  if printf '%s\n' "$text" | grep -qiE "^co-authored-by:.*($tools)|generated with .*($tools)"; then
    echo "$(git show -s --format='%h %s' "$c"): the message names an AI tool as co-author or generator"; bad=1
  fi
done
[ "$bad" = 0 ] && echo "commit messages: ok ($(git rev-list --count "$range") commits)"
exit $bad
