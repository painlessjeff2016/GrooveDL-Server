#!/usr/bin/env python3
"""Explicit candidate-only local rehearsal; never adopts an accepted Android/server pin."""
import argparse,hashlib,json,os,subprocess,tempfile
from pathlib import Path
BASE='24ba7894049c2684775121bd0989be40372f3b49'
ANDROID='4a181ea91a9bb68a40d3ee15359ae26a14948989'
SERVER=Path(__file__).resolve().parents[1]
def run(args,**kwargs):return subprocess.check_output([str(x) for x in args],**kwargs).decode().strip()
def need(value):
 if not value:raise RuntimeError('Candidate rehearsal preflight/check failed; private details withheld')
def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--android-source',type=Path,required=True);p.add_argument('--candidate-commit',required=True);p.add_argument('--certutil',type=Path,required=True);p.add_argument('--playwright-root',type=Path,required=True);p.add_argument('--confirm-local-candidate-not-adopted',action='store_true',required=True);a=p.parse_args();os.umask(0o077)
 android=a.android_source.resolve();candidate=a.candidate_commit
 need(len(candidate)==40 and all(c in '0123456789abcdef' for c in candidate) and candidate!=BASE)
 for source,pin in [(SERVER,candidate),(android,ANDROID)]:
  need(run(['git','-C',source,'rev-parse','HEAD'])==pin and not run(['git','-C',source,'status','--porcelain']))
 need(run(['git','-C',SERVER,'merge-base',BASE,candidate])==BASE)
 need(not os.environ.get('DOCKER_HOST') or os.environ['DOCKER_HOST'].startswith('unix://'))
 need(run(['docker','context','inspect','--format','{{.Endpoints.docker.Host}}']).startswith('unix://'))
 root=Path(tempfile.mkdtemp(prefix='recovery-candidate-',dir=android/'.local-build'));print('Private candidate evidence:',root,flush=True)
 def overlay(name):
  original=(android/'tools/phase_g'/name).read_text()
  need(original==run(['git','-C',android,'show',ANDROID+':tools/phase_g/'+name])+'\n')
  need(original.count("PIN='"+BASE+"'")==1)
  return original.replace("PIN='"+BASE+"'","PIN='"+candidate+"'").replace('ROOT=Path(__file__).resolve().parents[2]', 'ROOT=Path('+repr(str(android))+')')
 provenance={'candidate_only':True,'candidate_adopted':False,'accepted_server_pin':BASE,'candidate_server_commit':candidate,'accepted_android_commit':ANDROID,'adapter_overlays':{}}
 # These are isolated copies of the accepted build/rehearsal tools. Tracked Android files and pins are not edited.
 prepare=overlay('prepare_image.py');file=root/'prepare_candidate.py';file.write_text(prepare);provenance['adapter_overlays']['prepare_sha256']=hashlib.sha256(prepare.encode()).hexdigest()
 context=Path(run(['python3',file,'--server-source',SERVER],cwd=android));(root/'image-context.txt').write_text(str(context)+'\n');iid=root/'image.id'
 with (root/'docker-build.log').open('wb') as log:subprocess.run(['docker','build','--progress=plain','--iidfile',str(iid),'--label','org.groovedl.phase=g','--label','org.groovedl.server.commit='+candidate,str(context)],stdout=log,stderr=subprocess.STDOUT,check=True)
 provenance['image_id']=iid.read_text().strip();provenance['build']=json.loads((context/'provenance.json').read_text())
 browser=(android/'tools/phase_g/browser/rehearsal.mjs').read_text()
 need(browser==run(['git','-C',android,'show',ANDROID+':tools/phase_g/browser/rehearsal.mjs'])+'\n')
 # Playwright request routing disables HTTP cache. Use a local CONNECT-only
 # allowlist proxy instead, leaving browser caching operational and TLS opaque.
 old="await context.route('**/*',route=>{const url=route.request().url();if(url.startsWith(cfg.origin+'/'))return route.continue();external++;return route.abort();});"
 need(browser.count(old)==1)
 browser=browser.replace(old,"context.on('request',request=>{if(!request.url().startsWith(cfg.origin+'/'))external++;});")
 old="'network.proxy.type':0"
 need(browser.count(old)==1)
 browser=browser.replace(old,"'network.proxy.type':1,'network.proxy.ssl':'127.0.0.1','network.proxy.ssl_port':cfg.proxy_port,'network.proxy.http':'127.0.0.1','network.proxy.http_port':cfg.proxy_port,'network.proxy.no_proxies_on':'','network.proxy.allow_hijacking_localhost':true,'browser.cache.disk.enable':true,'browser.cache.memory.enable':true,'network.http.use-cache':true")
 marker=" await open(page);await login(page,cfg.users.A);await favourite(page,'G browser A');"
 extra="""
 const positiveBefore=(await control('cache-positive-count')).count;
 for(let i=0;i<2;i++){
  const body=await page.evaluate(async nonce=>{const r=await fetch('/_g/cache-positive',{cache:'default',headers:{'X-G-Pilot-Nonce':nonce}});return r.text();},cfg.nonce);
  need(body==='G_SYNTHETIC_CACHE_CONTROL');
 }
 need((await control('cache-positive-count')).count===positiveBefore+1);
 result.cases.cacheable_control_proves_browser_cache_enabled='PASS';
 const cacheBefore=(await control('recovery-count')).count;
 for(let i=0;i<2;i++){
  const response=await page.evaluate(async account=>{const r=await fetch('/api/v1/dataset/recovery',{cache:'default',headers:{'X-GrooveDL-Web':'1','X-GrooveDL-Account':account}});return {status:r.status,cache:r.headers.get('Cache-Control'),body:await r.text()};},cfg.users.A.user_id);
  need(response.status===200&&response.cache==='no-store'&&JSON.parse(response.body).account_id===cfg.users.A.user_id);
 }
 need((await control('recovery-count')).count===cacheBefore+2);result.cases.actual_default_cache_recovery_roundtrips='PASS';
"""
 need(browser.count(marker)==1);browser=browser.replace(marker,marker+extra)
 marker=" await page.locator('[data-view=favourites]').click();await expect(page.locator('#auth')).toBeVisible();"
 extra=""" const switchedBefore=(await control('recovery-count')).count;
 const wrongRecovery=await page.evaluate(async account=>{const r=await fetch('/api/v1/dataset/recovery',{cache:'default',headers:{'X-GrooveDL-Web':'1','X-GrooveDL-Account':account}});return {status:r.status,cache:r.headers.get('Cache-Control'),body:await r.text()};},cfg.users.A.user_id);
 need(wrongRecovery.status===409&&wrongRecovery.cache==='no-store'&&wrongRecovery.body==='');
 need((await control('recovery-count')).count===switchedBefore+1);result.cases.wrong_account_cannot_reuse_cached_recovery='PASS';
"""
 need(browser.count(marker)==1);browser=browser.replace(marker,extra+marker)
 browser_file=root/'browser_candidate.mjs';browser_file.write_text(browser);provenance['adapter_overlays']['browser_sha256']=hashlib.sha256(browser.encode()).hexdigest()
 stage=overlay('staging.py')
 stage=stage.replace("'-subj','/CN=G local browser fixture only'])","'-subj','/CN=G local browser fixture only','-addext','basicConstraints=critical,CA:TRUE','-addext','keyUsage=critical,keyCertSign,cRLSign','-addext','subjectKeyIdentifier=hash'])")
 stage=stage.replace('subjectAltName=DNS:localhost\\nextendedKeyUsage=serverAuth\\n','subjectAltName=DNS:localhost\\nbasicConstraints=critical,CA:FALSE\\nkeyUsage=critical,digitalSignature,keyEncipherment\\nextendedKeyUsage=serverAuth\\nsubjectKeyIdentifier=hash\\nauthorityKeyIdentifier=keyid,issuer\\n')
 stage=stage.replace("  if action=='hold':","  if action=='cache-positive-count':return {'count':self.checks.get('cache_positive_backend_requests',0)}\n  if action=='hold':")
 stage=stage.replace("  if action=='hold':","  if action=='recovery-count':return {'count':sum(v for (m,p,s),v in self.inventory.items() if m=='GET' and p=='/api/v1/dataset/recovery')}\n  if action=='hold':")
 stage=stage.replace(' def do_GET(self):self.exchange()', ' def do_GET(self):self.exchange()\n def do_HEAD(self):self.exchange()\n def do_OPTIONS(self):self.exchange()')
 old="  if path.startswith('/_g/'):"
 need(stage.count(old)==1)
 stage=stage.replace(old,"""  if path=='/_g/cache-positive' and self.command=='GET' and self.headers.get('X-G-Pilot-Nonce')==stage.nonce:
   with stage.lock:stage.checks['cache_positive_backend_requests']=stage.checks.get('cache_positive_backend_requests',0)+1
   self.reply(200,b'G_SYNTHETIC_CACHE_CONTROL',[('Cache-Control','public, max-age=3600'),('Content-Type','text/plain')]);return
"""+old)
 # The proxy only opens a socket to this run's local HTTPS endpoint; it cannot
 # contact an external origin and never decrypts or changes application headers.
 marker="def main():"
 tunnel="""import socketserver,select
class CacheTunnel(socketserver.StreamRequestHandler):
 def handle(self):
  line=self.rfile.readline(4097)
  for _ in range(64):
   header=self.rfile.readline(4097)
   if header in [b'\\r\\n',b'\\n',b'']:break
  else:return
  expected=('CONNECT localhost:'+str(self.server.target_port)+' HTTP/1.1').encode()
  if line.strip()!=expected:
   self.server.denied+=1;self.connection.sendall(b'HTTP/1.1 403 Forbidden\\r\\nContent-Length: 0\\r\\nConnection: close\\r\\n\\r\\n');return
  with socket.create_connection(('127.0.0.1',self.server.target_port),timeout=10) as upstream:
   self.server.allowed+=1;self.connection.sendall(b'HTTP/1.1 200 Connection Established\\r\\n\\r\\n')
   while True:
    ready,_,_=select.select([self.connection,upstream],[],[],30)
    if not ready:return
    for source in ready:
     data=source.recv(65536)
     if not data:return
     (upstream if source is self.connection else self.connection).sendall(data)
class CacheTunnelServer(socketserver.ThreadingTCPServer):
 daemon_threads=True
 def handle_error(self,*args):pass
"""
 need(stage.count(marker)==1);stage=stage.replace(marker,tunnel+marker)
 stage=stage.replace("server=None;receipt=","server=None;tunnel=None;receipt=")
 marker="  origin='https://localhost:'+str(server.server_port)"
 need(stage.count(marker)==1)
 stage=stage.replace(marker,marker+"\n  tunnel=CacheTunnelServer(('127.0.0.1',0),CacheTunnel);tunnel.target_port=server.server_port;tunnel.allowed=0;tunnel.denied=0;threading.Thread(target=tunnel.serve_forever,daemon=True).start()\n  c=http.client.HTTPConnection('127.0.0.1',tunnel.server_address[1],timeout=10);c.request('CONNECT','outside.invalid:443');r=c.getresponse();need(r.status==403 and r.read()==b'');c.close();stage.checks['tunnel_forbidden_destination_rejected']='PASS'")
 stage=stage.replace("need(result.returncode==0);receipt['browser']", "need(result.returncode==0 and tunnel.allowed>0);stage.checks['cache_test_private_tls_tunnels']=tunnel.allowed;stage.checks['blocked_external_tunnels']=tunnel.denied;receipt['browser']")
 stage=stage.replace('  if server:server.shutdown();server.server_close()', '  if tunnel:tunnel.shutdown();tunnel.server_close()\n  if server:server.shutdown();server.server_close()')
 start=stage.index("   if cache!=['no-store']:");end=stage.index("   need(b'SYNTHETIC_PRIVATE_SENTINEL'",start)
 # Assert backend policy. Never insert/repair Cache-Control in proxy output.
 stage=stage[:start]+"   need(cache==['no-store']);stage.checks['all_api_no_store']='PASS'\n"+stage[end:]
 old="    if normalized in stage.spec['paths']:";need(stage.count(old)==1)
 # Recovery error/HEAD bodies are intentionally empty, not JSON. Assert them separately below.
 stage=stage.replace(old,"    if normalized in stage.spec['paths'] and not (path=='/api/v1/dataset/recovery' and (self.command=='HEAD' or status!=200)):")
 marker="  cfg={'origin':origin,"
 need(stage.count(marker)==1)
 probe='''  recovery_matrix=[]
  def probe_recovery(method,fields,expected):
   c=http.client.HTTPSConnection('localhost',server.server_port,context=ssl.create_default_context(cafile=str(ca/'ca.pem')),timeout=20)
   try:
    c.putrequest(method,'/api/v1/dataset/recovery')
    for k,v in fields:c.putheader(k,v)
    c.endheaders();r=c.getresponse();raw=r.read();caches=r.headers.get_all('Cache-Control') or []
    need(r.status==expected and caches==['no-store'] and not r.headers.get('ETag') and not r.headers.get('Last-Modified') and not r.headers.get('Set-Cookie'))
    if method=='HEAD' or expected!=200:need(raw==b'')
    else:need(json.loads(raw)=={'account_id':stage.users['A']['user_id']})
    recovery_matrix.append({'method':method,'status':r.status,'cache_control':caches,'body_bytes':len(raw)})
   finally:c.close()
  auth=[('Authorization','Bearer '+stage.users['A']['token'])];account=[('X-GrooveDL-Account',stage.users['A']['user_id'])]
  for method,fields,expected in [('GET',auth+account,200),('GET',[],401),('GET',auth,409),('GET',auth+account+account,409),('GET',auth+account+[('If-None-Match','*')],200),('GET',[('If-None-Match','*')],401),('HEAD',auth+account,200),('HEAD',[],401),('HEAD',auth,409),('POST',[],405),('OPTIONS',[],405)]:probe_recovery(method,fields,expected)
  identity_before=stage.identity()
  stage.sql('ALTER TABLE devices RENAME TO G_recovery_fault_devices;')
  try:
   probe_recovery('GET',auth+account,500);probe_recovery('HEAD',auth+account,500);probe_recovery('GET',[],401)
  finally:stage.sql('ALTER TABLE G_recovery_fault_devices RENAME TO devices;')
  need(stage.api('GET','/api/v1/me',headers=dict(auth))[0]==200 and stage.identity()==identity_before)
  stage.checks['recovery_https_header_status_matrix']=recovery_matrix
'''
 stage=stage.replace(marker,probe+marker)
 stage=stage.replace("cfg={'origin':origin,","cfg={'proxy_port':tunnel.server_address[1],'origin':origin,")
 stage=stage.replace("receipt={'server_commit':PIN,", "receipt={'candidate_only':True,'candidate_adopted':False,'accepted_server_pin':'"+BASE+"','server_commit':PIN,")
 stage=stage.replace("else 'PASS_LOCAL_REHEARSAL_ONLY'", "else 'PASS_CANDIDATE_LOCAL_REHEARSAL_ONLY'")
 stage=stage.replace("ROOT/'tools/phase_g/browser/rehearsal.mjs'",'Path('+repr(str(browser_file))+')')
 file=root/'staging_candidate.py';file.write_text(stage);provenance['adapter_overlays']['stage_sha256']=hashlib.sha256(stage.encode()).hexdigest()
 (root/'provenance.json').write_text(json.dumps(provenance,indent=2)+'\n')
 with (root/'staging.log').open('wb') as log:result=subprocess.run(['python3',str(file),'--server-source',str(SERVER),'--image-id-file',str(iid),'--certutil',str(a.certutil.resolve()),'--playwright-root',str(a.playwright_root.resolve()),'--confirm-local-synthetic'],cwd=android,stdout=log,stderr=subprocess.STDOUT)
 need(result.returncode==0)
 first=(root/'staging.log').read_text().splitlines()[0];need(first.startswith('Private rehearsal receipt: '));receipt=json.loads((Path(first.split(': ',1)[1])/'receipt.json').read_text())
 need(receipt['server_commit']==candidate and receipt['accepted_server_pin']==BASE and receipt['candidate_adopted'] is False and receipt['cleanup'] is True and receipt['result']=='PASS_CANDIDATE_LOCAL_REHEARSAL_ONLY')
 (root/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
 need(run(['git','-C',android,'rev-parse','HEAD'])==ANDROID and not run(['git','-C',android,'status','--porcelain']))
 print('Candidate-only rehearsal passed; accepted pin unchanged; physical/live gates remain closed',flush=True)
if __name__=='__main__':main()
