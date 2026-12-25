#!/usr/bin/env python3
"""fake-greetd.py SOCKET LOG [PASSWORD]: speaks greetd's protocol and starts nothing.
Accepts one password ("right"); LOG gets every request but the password. The user "code" is
asked for a visible code (123) too, "open" for nothing, "broken" gets an error that is not
about the password."""
import json, os, socket, struct, sys, threading, time
path, log, word = sys.argv[1], open(sys.argv[2], "a", buffering=1), (sys.argv[3:] or ["right"])[0]
state = {"user": None, "ask": [], "ok": False}  # like greetd: one session for all connections

def handle(m):
    kind = m["type"]
    if kind == "cancel_session":
        state.update(user=None, ask=[], ok=False)
        return {"type": "success"}
    if kind == "create_session":
        if state["user"]:
            return {"type": "error", "error_type": "error", "description": "a session is already being configured"}
        u = m["username"]
        if u == "broken":
            return {"type": "error", "error_type": "error", "description": "PAM is not set up"}
        state.update(user=u, ok=True, ask=[] if u == "open" else [("secret", "Password: ", word)] + ([("info", "Look at your phone", None), ("visible", "Code: ", "123")] if u == "code" else []))
        return following()
    if kind == "post_auth_message_response":
        _, _, want = state["ask"].pop(0)
        if want is not None and m.get("response") != want:
            time.sleep(1)
            state["ok"] = False
            return {"type": "error", "error_type": "auth_error", "description": "pam_authenticate: AUTH_ERR"}
        return following()
    if kind == "start_session":
        if not state["user"] or state["ask"] or not state["ok"]:
            return {"type": "error", "error_type": "error", "description": "not logged in"}
        return {"type": "success"}

def following():
    if state["ask"]:
        kind, text, _ = state["ask"][0]
        return {"type": "auth_message", "auth_message_type": kind, "auth_message": text}
    return {"type": "success"}

def client(c):
    f = c.makefile("rb")
    while len(n := f.read(4)) == 4:
        m = json.loads(f.read(struct.unpack("=I", n)[0]))
        r = handle(m)
        if m.get("response"):
            m["response"] = "(right)" if r["type"] != "error" else "(wrong)"
        log.write(json.dumps(m) + " -> " + json.dumps(r) + "\n")
        b = json.dumps(r).encode()
        c.sendall(struct.pack("=I", len(b)) + b)

if os.path.exists(path):
    os.unlink(path)
s = socket.socket(socket.AF_UNIX)
s.bind(path)
s.listen()
while True:
    threading.Thread(target=client, args=(s.accept()[0],), daemon=True).start()
