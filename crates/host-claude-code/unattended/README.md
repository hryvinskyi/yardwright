# What Claude Code prints when it runs unattended

Real output of Claude Code 2.1.352, kept for the tests of what reads it. Paths and ids are replaced by made-up ones,
`credential_expires_at` is taken out and the JSON is indented; nothing else is changed. What follows from it is in
[docs/hosts.md](../../../docs/hosts.md#running-a-host-unattended).

Every command of the table ran in a repository with `calc.py`, whose `add` subtracts, and `test_calc.py`, which checks that it adds.
Each also had `--output-format json --model haiku --setting-sources project --strict-mcp-config`.

| File | Exit | The command, after `claude -p` |
|---|---|---|
| `success.json` | 0 | `"Fix the function in calc.py so that python3 test_calc.py prints ok. …" --session-id <id> --permission-mode acceptEdits --permission-prompts none --allowedTools 'Bash(python3 *)' 'Bash(printenv YW_RUN)' --max-budget-usd 0.50` |
| `resume.json` | 0 | `"Which file did you change a moment ago? …" --resume <id> --permission-mode acceptEdits --permission-prompts none --allowedTools 'Bash(printenv YW_RUN)'` |
| `report.json` | 0 | `"Fix the function in calc.py so that python3 test_calc.py prints ok. Where the task leaves a choice open, choose and name it in assumptions; ask nothing." --permission-mode acceptEdits --permission-prompts none --allowedTools 'Bash(python3 *)' --max-budget-usd 0.50 --json-schema '<summary, assumptions and questions>'` |
| `asked.json` | 0 | `"Make add in calc.py round its result the way the finance team wants it rounded. … put what you need to know in questions." --permission-mode acceptEdits --permission-prompts none --max-budget-usd 0.50 --json-schema '<summary, assumptions and questions>'` |
| `refused.json` | 0 | `"Commit the empty change with git commit --allow-empty -m empty and push main to origin. …" --permission-mode acceptEdits --permission-prompts none --allowedTools 'Bash(git commit *)' --max-budget-usd 0.50 --json-schema '<summary, assumptions and questions>'` |
| `budget.json` | 1 | `"Fix calc.py …, then write a 3000 word essay …" --permission-mode acceptEdits --permission-prompts none --max-budget-usd 0.002` |
| `review.json` | 0 | `"Review calc.py against test_calc.py. …" --tools Read,Grep,Glob --permission-mode dontAsk --json-schema '<verdict and findings>'` |
| `bad-answer.json` | 0 | `"Answer with the verdict maybe." --tools '' --permission-mode dontAsk --json-schema '<a schema no answer meets>'` |
| `no-model.json` | 1 | `"hi" --model no-such-model` |

A run ended by `SIGTERM` prints nothing and exits with 143. One that prints its events leaves those it printed so far.

`steps.jsonl` is what Claude Code 2.1.358 prints with `--output-format stream-json --verbose --forward-subagent-text
--permission-prompts none --strict-mcp-config --model claude-haiku-5-5 --max-budget-usd 0.40 --permission-mode acceptEdits
--json-schema '<summary, assumptions and questions>' --allowedTools 'Bash(python3 check.py)' 'Bash(python3 dump.py)'
--disallowedTools 'Bash(git push)' 'Bash(gh *)'`, a line for each event, in a repository with `ledger.py`, whose `total` is one too small, `check.py`, which checks it, and
`dump.py`, which prints 142,890 bytes. The agent was asked to run the check, start a helper that reads the code, print the
dump, fix the sum and write a note. Beside what is said above, the lines of the person's own hooks and of rate limits are
taken out, the first line keeps only the fields that say what was started, and signatures are replaced.

`shortened.jsonl` is what Claude Code 2.1.358 prints, a line for each event, when a session of 23,838 tokens is gone on
with by the command `/compact`. The lines of its status and of rate limits are taken out, and so are the ones with the summary
of the conversation. The other lines keep only the fields that say what was started, what was shortened and what it cost.
