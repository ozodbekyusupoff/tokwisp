"""A stand-in for the model API on localhost, for tests: it plays back a script and costs nothing."""
import json, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class FakeApi:
    """script(prompts, step, request) returns the content blocks of the next answer, or (status, error type, message)."""
    def __init__(self, script):
        fake = self
        self.requests = []

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_): pass

            def reply(self, status, body, kind="application/json"):
                self.send_response(status)
                if status == 429:  # what the real service sends to a subscription that is used up
                    for name, value in (("x-should-retry", "false"), ("anthropic-ratelimit-unified-status", "rejected"), ("anthropic-ratelimit-unified-representative-claim", "five_hour"), ("anthropic-ratelimit-unified-reset", str(int(time.time()) + 3600))): self.send_header(name, value)
                self.send_header("content-type", kind); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)

            def do_HEAD(self): self.reply(200, b"")
            def do_GET(self): self.reply(404, b"{}")

            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
                if "count_tokens" in self.path: return self.reply(200, b'{"input_tokens": 10}')
                if "/messages" not in self.path: return self.reply(404, b"{}")
                texts = lambda m: [m["content"]] if isinstance(m["content"], str) else [c.get("text", "") for c in m["content"] if c["type"] == "text"]
                prompts = [t for m in request["messages"] if m["role"] == "user" for t in texts(m) if t and not t.startswith("<")]
                main = bool(request.get("tools"))
                if main: fake.requests.append(request)
                answer = script(prompts, sum(m["role"] == "assistant" for m in request["messages"]), request) if main else [{"type": "text", "text": "ok"}]
                if isinstance(answer, tuple): return self.reply(answer[0], json.dumps({"type": "error", "error": {"type": answer[1], "message": answer[2]}}).encode())
                usage = {"input_tokens": 100, "cache_read_input_tokens": 2000, "cache_creation_input_tokens": 300, "output_tokens": 50}
                message = {"id": f"msg_{id(request)}", "type": "message", "role": "assistant", "model": request["model"], "stop_reason": "tool_use" if any(b["type"] == "tool_use" for b in answer) else "end_turn", "stop_sequence": None}
                if not request.get("stream"): return self.reply(200, json.dumps({**message, "content": answer, "usage": usage}).encode())
                events = [{"type": "message_start", "message": {**message, "content": [], "stop_reason": None, "usage": {**usage, "output_tokens": 1}}}]
                for i, b in enumerate(answer):
                    tool = b["type"] == "tool_use"
                    events += [{"type": "content_block_start", "index": i, "content_block": {**b, "input": {}} if tool else {"type": "text", "text": ""}},
                               {"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": json.dumps(b["input"])} if tool else {"type": "text_delta", "text": b["text"]}}, {"type": "content_block_stop", "index": i}]
                events += [{"type": "message_delta", "delta": {"stop_reason": message["stop_reason"], "stop_sequence": None}, "usage": {"output_tokens": 50}}, {"type": "message_stop"}]
                self.reply(200, "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode(), "text/event-stream")

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self): self.server.shutdown(); self.server.server_close()
