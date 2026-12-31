#!/usr/bin/env python3
"""An inert subprocess with the inspection and event surfaces used by the runner."""

import json
import os
import pathlib
import signal
import subprocess
import sys

args = sys.argv[1:]
profile = pathlib.Path(os.environ["CODEX_HOME"])
root = profile.parent
bin_dir = pathlib.Path(__file__).parent

assert profile == root / "profile"
assert pathlib.Path(os.environ["HOME"]) == root / "home"
assert "OPENAI_API_KEY" not in os.environ
if args == ["--version"]:
    print("codex-cli 0.179.0")
elif args[:2] == ["login", "status"]:
    if (bin_dir / "logged-out").exists():
        sys.exit("Not logged in")
    print("Logged in using ChatGPT", file=sys.stderr)
elif args == ["mcp", "list", "--json"]:
    print(json.dumps([{"name": "outside"}] if (bin_dir / "outside-mcp").exists() else []))
elif args[0] == "app-server":
    hook_file = profile / "hooks.json"
    with hook_file.open() as file:
        hooks = json.load(file)["hooks"]
    for line in sys.stdin:
        message = json.loads(line)
        method = message["method"]
        if method == "initialize":
            result = {"codexHome": str(profile)}
        elif method == "config/read":
            result = {
                "config": {"mcp_servers": {}, "plugins": {}, "marketplaces": {},
                           "projects": None, "cli_auth_credentials_store": "file"},
                "layers": [{"name": {"type": "user", "file": str(profile / "config.toml")},
                            "config": {}}],
            }
        elif method == "configRequirements/read":
            result = {"requirements": None}
        elif method == "hooks/list":
            entries = []
            for name, groups in hooks.items():
                handler = groups[0]["hooks"][0]
                event = handler["command"].split()[-1].replace("-", "_")
                entries.append({"key": f"{hook_file}:{event}:0:0", "eventName": name[0].lower() + name[1:],
                                "sourcePath": str(hook_file), "source": "user", "command": handler["command"],
                                "enabled": True, "isManaged": False, "trustStatus": "trusted",
                                "currentHash": "sha256:" + "1" * 64})
            result = {"data": [{"hooks": entries, "warnings": [], "errors": []}]}
        else:
            continue
        print(json.dumps({"id": message["id"], "result": result}), flush=True)
elif args[0] == "exec":
    assert "--strict-config" in args and "--ignore-rules" in args
    assert 'approval_policy="never"' in args
    assert not any("bypass" in arg or arg == "--trust" for arg in args)
    review = "read-only" in args
    with open(args[args.index("--output-schema") + 1]) as file:
        fields = json.load(file)["properties"]
    role = "review" if review else "implement"
    if review:
        assert "read-only" in args and "resume" not in args
        assert "verdict" in fields
        reply = json.dumps({"verdict": "approve", "findings": []})
    else:
        assert "workspace-write" in args
        pathlib.Path("refund.rs").write_text("fn refund() { skip_zero() }\n")
        assert "questions" in fields
        reply = json.dumps({"summary": "Skipped zero refunds.", "questions": [], "assumptions": []})
    (bin_dir / f"{role}-count").write_text("1\n")
    with (bin_dir / "codex-calls").open("a") as file:
        file.write(role + "\n")
    if review and (bin_dir / "crash-review").exists():
        (bin_dir / "crash-review").unlink()
        os.kill(os.getppid(), signal.SIGKILL)
        sys.exit(1)
    if not review or not (bin_dir / "skip-review-hooks").exists():
        payload = {"session_id": f"fixture-{role}", "cwd": os.getcwd(), "hook_event_name": "SessionStart"}
        subprocess.run(["@YW@", "hook", "codex", "session-start"], input=json.dumps(payload),
                       text=True, capture_output=True, check=True)
    if not review and (bin_dir / "alter-profile").exists():
        with (profile / "config.toml").open("a") as file:
            file.write("\n[mcp_servers.changed]\ncommand = 'false'\n")
    sys.stdin.read()
    events = [{"type": "thread.started", "thread_id": f"fixture-{role}"},
              {"type": "item.completed", "item": {"type": "agent_message", "text": reply}},
              {"type": "turn.completed", "usage": {"input_tokens": 30, "output_tokens": 10}}]
    for event in events:
        print(json.dumps(event))
else:
    raise SystemExit(2)
