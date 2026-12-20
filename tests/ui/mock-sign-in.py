# Stands in for signing in with OpenRouter. python3 mock-sign-in.py <port>
import json,hashlib,base64,sys
from urllib.parse import *
from http.server import *
codes={}
def ch(v): return base64.urlsafe_b64encode(hashlib.sha256(v.encode()).digest()).decode().rstrip('=')
class H(BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def out(s,o,code=200,ct='application/json',h={}):
        b=o if isinstance(o,bytes) else json.dumps(o).encode()
        s.send_response(code); s.send_header('content-type',ct); s.send_header('content-length',str(len(b)))
        for k,v in h.items(): s.send_header(k,v)
        s.end_headers(); s.wfile.write(b)
    def do_GET(s):
        u=urlparse(s.path); q=dict(parse_qsl(u.query))
        if u.path=='/key': return s.out({}, 200 if s.headers['authorization']=='Bearer sk-or-signed1234' else 401)
        if u.path=='/auth':
            c=f'code{len(codes)}'; codes[c]=q
            assert q['code_challenge_method']=='S256'
            back=q.get('callback_url')
            if not back: return s.out(f'<b id=c>{c}</b>'.encode(),200,'text/html')
            link=back+'?'+urlencode({'code':c,'state':q['state']}); no=back+'?'+urlencode({'error':'access_denied','state':q['state']})
            return s.out(f'<a id=ok href="{link}">ok</a> <a id=no href="{no}">no</a>'.encode(),200,'text/html')
        s.out({},404)
    def do_POST(s):
        raw=s.rfile.read(int(s.headers.get('content-length',0))).decode()
        if s.path=='/auth/keys':
            r=json.loads(raw); c=codes.pop(r['code'],None)
            if not c or ch(r['code_verifier'])!=c['code_challenge']: return s.out({'error':{'message':'Invalid code'}},403)
            return s.out({'key':'sk-or-signed1234'})
        s.out({},404)
ThreadingHTTPServer(('127.0.0.1',int(sys.argv[1])),H).serve_forever()
