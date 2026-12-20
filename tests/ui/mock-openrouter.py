# Stands in for OpenRouter: model lists, video jobs that progress, fail or are refused.
# python3 mock-openrouter.py <port> <log file>
import json,re,sys,time
from http.server import *
import os
F=os.path.dirname(os.path.abspath(__file__))+'/files/'; PORT=int(sys.argv[1]); jobs={}; log=open(sys.argv[2],'w')
class H(BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def out(s,o,code=200,ct='application/json'):
        b=o if isinstance(o,bytes) else json.dumps(o).encode()
        s.send_response(code); s.send_header('content-type',ct); s.send_header('content-length',str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_GET(s):
        if s.path=='/videos/models': return s.out(open(F+'video-models.json','rb').read())
        if s.path=='/images/models': return s.out({'data':[{'id':'google/gemini-3.1-flash-image','name':'Google: Nano','created':1,'supported_parameters':{'aspect_ratio':{'values':['1:1']},'input_references':{'max':4}}}]})
        m=re.match(r'/videos/([\w-]+)(/content)?',s.path)
        if m and m[1] in jobs:
            j=jobs[m[1]]; assert s.headers['authorization']=='Bearer testkey'
            if m[2]: return s.out(open(j['file'],'rb').read(),200,'video/mp4')
            j['n']+=1
            if j['n']==2: return s.out({},503)
            if j['n']<j['need']: return s.out({'status':'in_progress','progress':j['n']*10})
            if 'FAIL' in j['req']['prompt']: return s.out({'status':'failed','error':'Generated video rejected by content moderation.'})
            return s.out({'status':'completed','unsigned_urls':[f'http://127.0.0.1:{PORT}/videos/{m[1]}/content?index=0'],'usage':{'cost':0.5}})
        s.out({'error':{'message':'nope'}},404)
    def do_POST(s):
        r=json.loads(s.rfile.read(int(s.headers['content-length'])))
        for f in r.get('frame_images',[]): f['image_url']['url']=f['image_url']['url'][:30]
        log.write(json.dumps(r)+'\n'); log.flush()
        if 'REFUSE' in r['prompt']: return s.out({'error':{'message':'Prompt was flagged'}},403)
        i=f'job-{len(jobs)+1}-{int(time.time())}'; jobs[i]={'n':0,'req':r,'need':int(re.search(r'NEED(\d+)',r['prompt'])[1]) if 'NEED' in r['prompt'] else 4,'file':F+'clip.webm'}
        s.out({'id':i,'polling_url':f'http://127.0.0.1:{PORT}/videos/{i}','status':'pending'},202)
ThreadingHTTPServer(('127.0.0.1',PORT),H).serve_forever()
