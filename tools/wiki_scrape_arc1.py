# -*- coding: utf-8 -*-
# SPDX-License-Identifier: GPL-3.0-only
import argparse,sys,time,urllib.error,urllib.parse,urllib.request
from pathlib import Path
URLS={'central':'https://wiki.wizard101central.com/wiki/api.php','fandom':'https://wizard101.fandom.com/api.php'}
def main():
 p=argparse.ArgumentParser(description='Polite MediaWiki JSON cache fetcher.');p.add_argument('titles',nargs='+');p.add_argument('--source',choices=URLS,default='central');p.add_argument('--delay',type=float,default=2.5);p.add_argument('--user-agent',default='WDT-Arc1-Research/1.0 (offline research)');p.add_argument('--cache-dir',type=Path,default=Path('local_ref/wiki_cache'));a=p.parse_args()
 if a.delay<2.5:p.error('--delay must be >= 2.5 seconds')
 a.cache_dir.mkdir(parents=True,exist_ok=True)
 for i,title in enumerate(a.titles):
  if i:time.sleep(a.delay)
  query=urllib.parse.urlencode({'action':'query','prop':'revisions','rvprop':'content','format':'json','formatversion':2,'titles':title});req=urllib.request.Request(URLS[a.source]+'?'+query,headers={'User-Agent':a.user_agent,'Accept':'application/json'})
  try:
   with urllib.request.urlopen(req,timeout=20) as response:payload=response.read()
  except urllib.error.HTTPError as error:
   if error.code in (403,429):print('HTTP {}; stopping politely. Use local_ref reference sources.'.format(error.code),file=sys.stderr)
   else:print('HTTP {}; stopping without retry.'.format(error.code),file=sys.stderr)
   return 2
  except urllib.error.URLError as error:print('Network error; stopping without retry: {}'.format(error.reason),file=sys.stderr);return 2
  out=a.cache_dir/(title.replace('/','_').replace('\\','_')+'.json');out.write_bytes(payload);print('cached {} -> {}'.format(title,out))
 return 0
if __name__=='__main__':raise SystemExit(main())
