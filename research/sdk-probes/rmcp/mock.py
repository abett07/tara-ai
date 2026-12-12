import http.server, threading, subprocess, json, sys
from pathlib import Path
binary=sys.argv[1]
for mode in ['success','expired','redirect','oversized']:
    counts={}
    class H(http.server.BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):self.send_response(405);self.end_headers()
        def do_DELETE(self):self.send_response(204);self.end_headers()
        def do_POST(self):
            n=int(self.headers.get('Content-Length','0'))
            if not 0<n<=65536:self.send_error(400);return
            v=json.loads(self.rfile.read(n)); method=v['method'];counts[method]=counts.get(method,0)+1
            if self.path!='/mcp':
                counts['redirected']=counts.get('redirected',0)+1;self.send_error(400);return
            if method=='initialize':
                result={'protocolVersion':'2025-11-25','capabilities':{'tools':{}},'serverInfo':{'name':'synthetic','version':'1'}}
            elif method=='notifications/initialized':
                self.send_response(202);self.end_headers();return
            elif method=='tools/list':
                result={'tools':[{'name':'fixture_read','inputSchema':{'type':'object'}}]}
            elif method=='tools/call':
                if mode=='expired':self.send_response(404);self.end_headers();return
                if mode=='redirect':
                    self.send_response(307);self.send_header('Location','/redirected');self.end_headers();return
                result={'content':[{'type':'text','text':'fixture' if mode!='oversized' else 'x'*300000}],'isError':False}
            else:
                self.send_error(400);return
            data=json.dumps({'jsonrpc':'2.0','id':v['id'],'result':result}).encode()
            self.send_response(200);self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(data)))
            if method=='initialize':self.send_header('Mcp-Session-Id','synthetic-session')
            self.end_headers()
            try:self.wfile.write(data)
            except (BrokenPipeError,ConnectionResetError):pass
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),H)
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    try:
        subprocess.run([binary,str(server.server_port),mode],check=True,timeout=20)
        assert counts.get('initialize')==1,counts
        assert counts.get('tools/call')==1,counts
        assert counts.get('redirected',0)==0,counts
        print(mode,'actual mock server: one call, no replay, no redirect',flush=True)
    finally:server.shutdown();server.server_close();thread.join()
