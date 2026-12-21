# What Claude Code prints when it runs unattended

Real output of Claude Code 2.1.352, kept for the tests of what reads it. Paths and ids are replaced by made-up ones,
`credential_expires_at` is taken out and the JSON is indented; nothing else is changed. What follows from it is in
[docs/hosts.md](../../../docs/hosts.md#running-a-host-unattended).

Every command ran in a repository with `calc.py`, whose `add` subtracts, and `test_calc.py`, which checks that it adds.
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

A run ended by `SIGTERM` prints nothing and exits with 143.
