# SPDX-License-Identifier: GPL-3.0-only
"""Minimal WDI v1 stdio handshake smoke client."""

import subprocess
import sys
import json


def main():
    engine = sys.argv[1] if len(sys.argv) > 1 else "wdt-engine"
    process = subprocess.Popen(
        [engine],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        universal_newlines=True,
        bufsize=1,
    )
    assert process.stdin is not None and process.stdout is not None
    masked_view = {
        "visibility": "masked",
        "position": {
            "observer": {"team": "Player", "slot": 0},
            "round": 1,
            "combatants": [],
        },
    }
    process.stdin.write("wdi\nisready\nwdinewgame\n")
    process.stdin.write(
        "position wdpos v1:{}\n".format(json.dumps(masked_view, separators=(",", ":")))
    )
    process.stdin.write("legal\neval\ngo samples 4\n")
    process.stdin.flush()
    output_lines = []
    while True:
        line = process.stdout.readline()
        if not line:
            break
        output_lines.append(line.rstrip())
        if line.startswith("bestmove "):
            break
    process.stdin.write("quit\n")
    process.stdin.flush()
    output = "\n".join(output_lines)
    return_code = process.wait()
    expected = ("id name wdt-engine", "id author WDT", "wdiok", "readyok")
    missing = [response for response in expected if response not in output]
    if return_code != 0 or missing:
        print(
            "WDI handshake failed, missing={}, exit={}".format(missing, return_code),
            file=sys.stderr,
        )
        return 1
    print("WDI v1 handshake OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
