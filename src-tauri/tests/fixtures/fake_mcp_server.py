#!/usr/bin/env python3
"""A minimal MCP server over stdio for tests. Behaviour is chosen with FAKE_MCP_MODE."""
import json, os, sys

MODE = os.environ.get("FAKE_MCP_MODE", "json")
TOOL = "get_job_details"

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, mid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {
            "protocolVersion": msg["params"]["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "fake-linkedin", "version": "0.0.1"},
        }})
    elif method == "tools/list":
        send({"jsonrpc": "2.0", "id": mid, "result": {"tools": [{
            "name": TOOL,
            "description": "Get a job",
            "inputSchema": {"type": "object", "properties": {"job_id": {"type": "string"}}, "required": ["job_id"]},
        }]}})
    elif method == "tools/call":
        args = msg["params"].get("arguments") or {}
        if MODE == "error":
            send({"jsonrpc": "2.0", "id": mid, "result": {"isError": True, "content": [{"type": "text", "text": "not logged in"}]}})
        elif MODE == "echo_args":
            send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": json.dumps({"title": "Echo", "company": "Args", "description": "x" * 100 + json.dumps(args) + os.environ.get("FAKE_SECRET", "")})}]}})
        elif MODE == "text":
            send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "Plain text about the job. " * 10}]}})
        else:
            job = {"job": {"title": "Engenheiro de IA", "company": {"name": "Acme"}, "location": "Brasil",
                           "description": "Sobre a vaga: " + "construir sistemas em Rust. " * 6}}
            send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": json.dumps(job)}]}})
