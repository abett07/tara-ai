#!/usr/bin/env python3
"""Trusted local, read-only MCP bridge for the fixed SearXNG service.
Explicit foreground process; no credentials, provider access or browser access.
"""
import argparse
import datetime
import ipaddress
import json
from pathlib import Path
import re
import unicodedata
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlencode, urlsplit
from urllib.request import build_opener, ProxyHandler, HTTPRedirectHandler, Request

VERSION = "2025-11-25"
HOST = "127.0.0.1"
PORT = 8766
SOURCE = "http://127.0.0.1:8080/search"
DEFINITION = json.loads((Path(__file__).resolve().parent.parent / "assets/tools/search-definition.json").read_text())
LIMIT = 512 * 1024
JOB_HOSTS = ("job-boards.greenhouse.io", "boards.greenhouse.io", "jobs.lever.co", "jobs.eu.lever.co", "apply.workable.com", "wellfound.com")
class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        raise ValueError("Redirect refused")

def clean(value, limit):
    if not isinstance(value, str):
        return ""
    return " ".join("".join(" " if unicodedata.category(c)=="Cc" else c for c in value).split())[:limit]

def public_url(value):
    if not isinstance(value,str) or len(value)>2048 or any(ord(c)<33 or ord(c)==127 for c in value):
        return None
    try:
        p=urlsplit(value)
        host=p.hostname
        if p.scheme!="https" or not host or p.username or p.password or p.port not in (None,443) or p.fragment or "." not in host:
            return None
        if host.endswith((".local",".localhost",".internal",".test",".invalid")) or not re.fullmatch(r"[a-z0-9.-]+",host):
            return None
        try:
            ipaddress.ip_address(host)
            return None
        except ValueError:
            if not any(c.isalpha() for c in host):
                return None
        return value
    except ValueError:
        return None

def arguments(value):
    if not isinstance(value,dict) or set(value)!={"mode","query"} or value["mode"] not in ("jobs","scout","web"):
        raise ValueError("Invalid search arguments")
    query=value["query"]
    if not isinstance(query,str) or not query.strip() or query!=query.strip() or len(query.encode("utf-8"))>512 or any(unicodedata.category(c)=="Cc" for c in query):
        raise ValueError("Invalid search query")
    return value["mode"],query

def normalize(raw,mode):
    if not isinstance(raw,dict) or not isinstance(raw.get("results"),list):
        raise ValueError("Malformed upstream result")
    results=[]
    seen=set()
    for item in raw["results"][:200]:
        if not isinstance(item,dict):
            continue
        url=public_url(item.get("url"))
        if not url or url in seen:
            continue
        if mode=="jobs" and urlsplit(url).hostname not in JOB_HOSTS:
            continue
        title=clean(item.get("title"),240)
        if not title:
            continue
        seen.add(url)
        results.append({"title":title,"url":url,"snippet":clean(item.get("content"),600)})
        if len(results)==20:
            break
    return results

def search(args):
    mode,query=arguments(args)
    # Bind actual upstream search to the approved mode and text, without
    # injecting candidate profile, memory, credentials or chat history.
    effective=query
    if mode=="jobs":
        effective="("+query+") ("+" OR ".join("site:"+host for host in JOB_HOSTS)+")"
    url=SOURCE+"?"+urlencode({"q":effective,"format":"json"})
    opener=build_opener(ProxyHandler({}),NoRedirect())
    with opener.open(Request(url,headers={"Accept":"application/json","Accept-Encoding":"identity"}),timeout=12) as response:
        if response.status!=200 or response.headers.get_content_type()!="application/json":
            raise ValueError("Unexpected upstream response")
        body=response.read(LIMIT+1)
        if len(body)>LIMIT:
            raise ValueError("Upstream result exceeds size limit")
    raw=json.loads(body)
    results=normalize(raw,mode)
    warnings=raw.get("unresponsive_engines",[])
    return {"source":"local SearXNG","mode":mode,"query":query,"effective_query":effective,
            "retrieved_at":datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "unresponsive_engine_count":len(warnings) if isinstance(warnings,list) else None,
            "results":results,"notice":"Untrusted public search snapshots; not verified vacancies, leads or contact information. No external action taken."}

class Handler(BaseHTTPRequestHandler):
    def setup(self):
        super().setup()
        self.connection.settimeout(15)
    def log_message(self,*args):
        pass
    def reply(self,status,body=None):
        data=json.dumps(body,ensure_ascii=False).encode() if body is not None else b""
        self.send_response(status)
        self.send_header("Content-Type","application/json")
        self.send_header("Content-Length",str(len(data)))
        self.send_header("Connection","close")
        self.end_headers()
        self.wfile.write(data)
    def do_POST(self):
        if self.path!="/mcp" or self.headers.get("Host")!=f"{HOST}:{self.server.server_port}" or self.headers.get("Origin") is not None:
            self.reply(403);return
        if self.headers.get_content_type()!="application/json" or self.headers.get("Transfer-Encoding"):
            self.reply(415);return
        try:
            n=int(self.headers.get("Content-Length","0"))
            if not 0<n<=8192:
                self.reply(413);return
            req=json.loads(self.rfile.read(n))
            if not isinstance(req,dict) or req.get("jsonrpc")!="2.0":
                raise ValueError()
            method=req.get("method")
            ident=req.get("id")
            params=req.get("params",{})
            if method=="notifications/initialized" and ident is None:
                self.reply(202);return
            if type(ident) is not int or ident<0 or not isinstance(params,dict):
                raise ValueError()
            if method=="initialize" and params.get("protocolVersion")==VERSION:
                result={"protocolVersion":VERSION,"capabilities":{"tools":{}},"serverInfo":{"name":"tara-public-search","version":"1"}}
            elif method=="tools/list":
                result={"tools":[DEFINITION]}
            elif method=="tools/call" and params.get("name")==DEFINITION["name"]:
                try:
                    data=search(params.get("arguments"))
                    result={"content":[{"type":"text","text":json.dumps(data,ensure_ascii=False)}],"structuredContent":data}
                except (ValueError,OSError,TypeError,UnicodeError):
                    result={"isError":True,"content":[{"type":"text","text":"Search failed or invalid query; no complete search result."}]}
            else:
                raise ValueError()
            self.reply(200,{"jsonrpc":"2.0","id":ident,"result":result})
        except (ValueError,OSError,TypeError):
            self.reply(400)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    with HTTPServer((HOST,PORT),Handler) as server:
        print(f"Trusted public search MCP listening on {HOST}:{PORT}/mcp",flush=True)
        server.serve_forever()
if __name__=="__main__":
    main()
