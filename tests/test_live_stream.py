"""Check that committed text crosses both sockets while inference is still running."""

import json
import threading

import pytest
from test_studio import login


@pytest.mark.parametrize("route", ["chat/completions", "responses"])
def test_text_precedes_completion_through_studio(system, monkeypatch, route):
    release = threading.Event()
    execute = system.backend.execute
    monkeypatch.setattr(
        system.backend, "stream_plan", lambda p, emit: (p, emit), raising=False
    )

    def generate(plan):
        body, emit = plan
        emit("content", "4")
        if not release.wait(3):
            raise RuntimeError("No client observed the partial answer")
        return execute(body)

    monkeypatch.setattr(system.backend, "execute", generate)
    payload = {"stream": True}
    if route == "responses":
        payload["input"] = "Question"
    else:
        payload.update(
            messages=[{"role": "user", "content": "Question"}],
            stream_options={"include_usage": True},
        )
    events, pieces = [], []
    with (
        login(system) as client,
        client.stream(
            "POST", "/api/playground/" + route, json=payload
        ) as response,
    ):
        assert response.status_code == 200
        for line in response.iter_lines():
            if not line.startswith("data: ") or line == "data: [DONE]":
                continue
            event = json.loads(line[6:])
            events.append(event)
            if route == "responses":
                delta = (
                    event.get("delta")
                    if event.get("type") == "response.output_text.delta"
                    else None
                )
            else:
                delta = (
                    (event.get("choices") or [{}])[0]
                    .get("delta", {})
                    .get("content")
                )
            if delta:
                pieces.append(delta)
                if not release.is_set():
                    assert delta == "4"
                    release.set()
    assert pieces == ["4", "2"]
    if route == "responses":
        assert [e["sequence_number"] for e in events] == list(
            range(len(events))
        )
        assert events[0]["response"]["id"] == events[-1]["response"]["id"]
        assert events[-1]["response"]["output"][0]["content"][0]["text"] == "42"
        assert len({e["item_id"] for e in events if "item_id" in e}) == 1
    else:
        assert len({e["id"] for e in events}) == 1
        assert events[-1]["usage"]["completion_tokens"] == 2


def test_saved_session_rejects_stale_and_cross_endpoint_writes(system):
    session = {
        "user": "studio-00000000-0000-4000-8000-000000000001",
        "turns": [],
        "options": {},
    }
    route = "/api/playground/session"
    with login(system) as c:
        data = c.get(route).json()
        assert data["session"] is None
        body = {**data, "session": session}
        assert (
            c.put(
                route, json={**body, "endpoint": "https://elsewhere.invalid/v1"}
            ).status_code
            == 409
        )
        assert c.put(route, json=body).json() == {"revision": 1}
        assert c.put(route, json=body).status_code == 409
        assert c.get(route).json()["session"] == session
