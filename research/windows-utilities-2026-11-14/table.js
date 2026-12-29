'use strict';
(function(root){
 function ordered(tools,key,source='SourceForge',scale=5){
  const value=t=>key==='stars'?t.github?.stars:key==='rating'?(t.user_rating?.source===source&&t.user_rating.scale===scale?t.user_rating.value:null):key==='reviews'?(t.user_rating?.source===source&&t.user_rating.scale===scale?t.user_rating.count:null):t.priority;
  return [...tools].sort((a,b)=>{const x=value(a),y=value(b);if(x==null&&y!=null)return 1;if(y==null&&x!=null)return -1;if(x!=null&&y!=null&&x!==y)return key==='priority'?x-y:y-x;return a.name.localeCompare(b.name);});
 }
 function buildIndex(tools){return new Map(tools.map(t=>[t,JSON.stringify(t).toLowerCase()]));}
 function filterTools(tools,index,q,cat,licensed){q=String(q).toLowerCase();return tools.filter(t=>(!cat||t.category===cat)&&(!licensed||!/proprietary|unresolved|custom/i.test(t.license))&&index.get(t).includes(q));}
 if(typeof module!=='undefined')module.exports={ordered,buildIndex,filterTools};
 if(!root.document)return;
 const $=id=>document.getElementById(id);
 fetch('catalog.json').then(r=>{if(!r.ok)throw Error('Catalog unavailable');return r.json();}).then(c=>{
  for(const cat of [...new Set(c.tools.map(t=>t.category))].sort()){const o=document.createElement('option');o.value=cat;o.textContent=cat;$('category').append(o);}
  for(const key of [...new Set(c.tools.filter(t=>t.user_rating).map(t=>`${t.user_rating.source}|${t.user_rating.scale}`))].sort()){const o=document.createElement('option');o.value=key;o.textContent=key.replace('|',' /');$('rating-source').append(o);}
  const index=buildIndex(c.tools),rowCache=new Map();
  let waveRows=[],waveOffset=0;
  const recordId=t=>'tool-'+encodeURIComponent(String(t.id));
  function wave(){const list=waveRows.slice(waveOffset,waveOffset+6);$('wave-count').textContent=list.length?`${waveOffset+1}–${waveOffset+list.length} / ${waveRows.length}`:'No matching tools';$('wave-next').disabled=waveRows.length<=6;const links=list.map((t,i)=>{const a=document.createElement('a');a.className='wave-link';a.href='#'+recordId(t);a.textContent=t.name;a.style.setProperty('--drop',i);a.addEventListener('click',e=>{e.preventDefault();const tr=rowCache.get(t);if(tr){history.replaceState(null,'',a.href);tr.scrollIntoView({block:'center'});tr.focus({preventScroll:true});}});return a});$('wave-projects').replaceChildren(...links)}
  $('wave-next').addEventListener('click',()=>{waveOffset=(waveOffset+6)%waveRows.length;wave()});
  function cell(row,text,url){const td=document.createElement('td');if(url){const a=document.createElement('a');a.href=url;a.textContent=text;td.append(a);}else td.textContent=text;row.append(td);}
  function draw(){const [source,scale]=$('rating-source').value.split('|');const q=$('query').value.toLowerCase(),cat=$('category').value;const rows=ordered(filterTools(c.tools,index,q,cat,$('licensed').checked),$('sort').value,source,Number(scale));const rendered=[];for(const t of rows){if(rowCache.has(t)){rendered.push(rowCache.get(t));continue}const tr=document.createElement('tr');tr.id=recordId(t);tr.tabIndex=-1;cell(tr,t.name,t.official_url);cell(tr,t.category);cell(tr,String(t.priority));cell(tr,t.github?`${t.github.stars.toLocaleString()} · ${t.github.observed_at.slice(0,10)}`:'Not recorded',t.github?.url);const v=t.user_rating;cell(tr,v?`${v.value}/${v.scale} · ${v.count} reviews · ${v.source} · ${v.observed_at}`:'Not rated in this snapshot',v?.url);cell(tr,t.standout_features);cell(tr,t.license+' — '+t.reuse);cell(tr,t.risk);cell(tr,t.windows_support);cell(tr,t.evidence_status);cell(tr,t.evaluation);const td=document.createElement('td');for(const [i,url] of t.sources.entries()){const a=document.createElement('a');a.href=url;a.textContent=`Source ${i+1}`;td.append(a,document.createElement('br'));}tr.append(td);rowCache.set(t,tr);rendered.push(tr)}$('rows').replaceChildren(...rendered);$('count').textContent=`${rows.length} of ${c.tools.length} tools shown`;waveRows=rows;waveOffset=0;wave();}
  for(const id of ['query','category','sort','rating-source','licensed'])$(id).addEventListener('input',draw);document.addEventListener('keydown',e=>{if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();$('query').focus();$('query').select()}});draw();
 }).catch(e=>{$('count').textContent=e.message+'; use catalog.json or README.md.';});
})(globalThis);
