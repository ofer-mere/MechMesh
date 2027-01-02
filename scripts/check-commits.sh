#!/usr/bin/env bash
# Fails when a commit in the range names an AI tool as its author or co-author.
# The rule is in CLAUDE.md: a commit is authored by the person who makes it.
# It looks at addresses and at the lines that tools add, never at a person's name.
#   bash scripts/check-commits.sh <base>..<head>
set -eu
range="${1:?usage: check-commits.sh <base>..<head>}"
# Addresses under which AI tools sign commits.
mail='anthropic\.com|openai\.com|cursor\.com|aider\.chat|codeium\.com|copilot@|\+copilot@|devin-ai-integration|google-labs-jules'
bad=0
for c in $(git rev-list "$range"); do
  who=$(git show -s --format='%ae %ce' "$c")
  text=$(git show -s --format='%B' "$c")
  if printf '%s\n' "$who" | grep -qiE "$mail"; then
    echo "$(git show -s --format='%h %s' "$c"): the author or committer is an AI tool"; bad=1
  fi
  if printf '%s\n' "$text" | grep -qiE "^co-authored-by:.*<[^>]*($mail)[^>]*>"; then
    echo "$(git show -s --format='%h %s' "$c"): the message names an AI tool as co-author"; bad=1
  fi
  if printf '%s\n' "$text" | grep -qiE 'generated (with|by) \[?(claude|copilot|cursor|codex|aider|devin|gemini|chatgpt|windsurf)'; then
    echo "$(git show -s --format='%h %s' "$c"): the message says that an AI tool generated it"; bad=1
  fi
done
[ "$bad" = 0 ] && echo "commit messages: ok ($(git rev-list --count "$range") commits)"
exit $bad
