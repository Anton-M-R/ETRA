"""Model providers for the host broker. One request in, one normalized reply out.

A provider never retries. The host must know whether each request left this machine.
"""

import http.client
import json
import math
import os
import urllib.parse
from decimal import Decimal

from etra_client import EtraError

MAX_REPLY = 16 * 1024 * 1024
# These statuses report a request that the provider refused before running the model.
REFUSED = {400, 401, 403, 404, 413, 422, 429}
# Tokens that a provider can add to a request, such as its tool instructions.
HIDDEN_INPUT = 8192


class NotSent(Exception):
    """The connection failed before any request bytes were written."""


class Uncertain(Exception):
    """The request may have reached the provider."""


class Refused(Exception):
    """The provider answered that it did not run the request."""


class Provider:
    def __init__(self, model, max_output, price_input, price_output, base_url, timeout):
        self.model = model
        self.max_output = max_output
        self.price_input = price_input
        self.price_output = price_output
        self.timeout = timeout
        self.url = urllib.parse.urlsplit(base_url or self.BASE)
        # The key goes only to the fixed provider host, or to a test server on this machine.
        if base_url and (self.url.scheme != "http" or self.url.hostname != "127.0.0.1"):
            raise EtraError("denied: --base-url permits only http://127.0.0.1")
        self.key = os.environ.get(self.KEY)
        if not self.key:
            raise EtraError(f"missing_input: set {self.KEY}")

    def cost(self, input_tokens, output_tokens):
        """Dollars per million tokens equal micro-dollars per token."""
        return math.ceil(input_tokens * self.price_input + output_tokens * self.price_output)

    def maximum(self, body):
        """A token covers at least one byte, so the byte count bounds the visible input."""
        return max(1, self.cost(len(body) + HIDDEN_INPUT, self.max_output))

    def send(self, body):
        secure = self.url.scheme == "https"
        kind = http.client.HTTPSConnection if secure else http.client.HTTPConnection
        connection = kind(self.url.hostname, self.url.port, timeout=self.timeout)
        try:
            connection.connect()
        except OSError as error:
            raise NotSent(type(error).__name__) from None
        try:
            headers = {"Content-Type": "application/json", **self.headers()}
            connection.request("POST", self.PATH, body, headers)
            response = connection.getresponse()
            data = response.read(MAX_REPLY + 1)
            if response.status in REFUSED:
                raise Refused(f"HTTP {response.status}")
            if response.status != 200 or len(data) > MAX_REPLY:
                raise Uncertain(f"HTTP {response.status}")
            reply = json.loads(data)
            if not isinstance(reply, dict):
                raise Uncertain("unexpected reply")
            return reply
        except (OSError, http.client.HTTPException, ValueError) as error:
            raise Uncertain(type(error).__name__) from None
        finally:
            connection.close()

    def usage(self, reply):
        """Actual cost at the owner's prices, or None if the provider reported no usage."""
        usage = reply.get("usage") or {}
        counts = [usage.get("input_tokens"), usage.get("output_tokens")]
        if not all(isinstance(n, int) and n >= 0 for n in counts):
            return None
        # Caching is never requested. If it appears, count it at the highest published rate.
        extra = sum(usage.get(k) or 0 for k in self.EXTRA_INPUT)
        return self.cost(counts[0] + 2 * extra, counts[1])


class OpenAI(Provider):
    BASE = "https://api.openai.com"
    PATH = "/v1/responses"
    KEY = "OPENAI_API_KEY"
    EXTRA_INPUT = ()

    def headers(self):
        return {"Authorization": f"Bearer {self.key}"}

    def begin(self, system, prompt, tools):
        self.items = [{"role": "user", "content": prompt}]
        self.fixed = {
            "model": self.model,
            "instructions": system,
            "max_output_tokens": self.max_output,
            "store": False,
            "include": ["reasoning.encrypted_content"],
            "tools": [
                {
                    "type": "function",
                    "name": name,
                    "description": spec["description"],
                    "parameters": spec["schema"],
                    "strict": False,
                }
                for name, spec in tools.items()
            ],
        }

    def body(self):
        return json.dumps({**self.fixed, "input": self.items}).encode()

    def read(self, reply):
        """Return the tool calls, the visible text and why the turn ended."""
        output = reply.get("output") or []
        self.items += output
        text = "".join(
            part.get("text", "")
            for item in output
            if item.get("type") == "message"
            for part in item.get("content") or []
        )
        calls = []
        if reply.get("status") == "completed":
            for item in output:
                if item.get("type") == "function_call":
                    calls.append((item["call_id"], item["name"], item["arguments"]))
        return calls, text, str(reply.get("status"))

    def answer(self, results):
        for identity, text, _ in results:
            self.items.append(
                {"type": "function_call_output", "call_id": identity, "output": text}
            )


class Anthropic(Provider):
    BASE = "https://api.anthropic.com"
    PATH = "/v1/messages"
    KEY = "ANTHROPIC_API_KEY"
    EXTRA_INPUT = ("cache_creation_input_tokens", "cache_read_input_tokens")

    def headers(self):
        return {"x-api-key": self.key, "anthropic-version": "2026-10-21"}

    def begin(self, system, prompt, tools):
        self.items = [{"role": "user", "content": prompt}]
        # Refusal fallbacks stay off. They would let another model answer.
        self.fixed = {
            "model": self.model,
            "system": system,
            "max_tokens": self.max_output,
            "tools": [
                {
                    "name": name,
                    "description": spec["description"],
                    "input_schema": spec["schema"],
                }
                for name, spec in tools.items()
            ],
        }

    def body(self):
        return json.dumps({**self.fixed, "messages": self.items}).encode()

    def read(self, reply):
        content = reply.get("content") or []
        self.items.append({"role": "assistant", "content": content})
        text = "".join(b.get("text", "") for b in content if b.get("type") == "text")
        reason = str(reply.get("stop_reason"))
        calls = []
        if reason == "tool_use":
            for block in content:
                if block.get("type") == "tool_use":
                    calls.append((block["id"], block["name"], block["input"]))
        return calls, text, reason

    def answer(self, results):
        self.items.append(
            {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": identity,
                        "content": text,
                        "is_error": failed,
                    }
                    for identity, text, failed in results
                ],
            }
        )


PROVIDERS = {"openai": OpenAI, "anthropic": Anthropic}


def price(text):
    value = Decimal(text)
    if not value.is_finite() or value <= 0:
        raise ValueError("expected a positive price")
    return value
