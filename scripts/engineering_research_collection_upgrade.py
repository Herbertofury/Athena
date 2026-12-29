"""Deterministic native research-workbench adaptation of the retained explorer.
The standalone historical explorer and its catalog are not rewritten.
"""

def replace_checked(s, old, new, count=None):
    hits=s.count(old)
    if hits==0 or (count is not None and count>0 and hits<count):
        raise ValueError(f"Research adapter source anchor changed: {old[:100]!r}")
    return s.replace(old,new) if count is None else s.replace(old,new,count)

def upgrade_core(s):
    anchor='export function queryCatalog(catalog, state) {'
    assert anchor in s
    index="""// An immutable loaded catalog is indexed once, preserving the original literal query semantics.
const catalogIndexes = new WeakMap();
export function prepareCatalog(catalog) {
  const layerLabels = new Map((catalog.layers || []).map(l => [l.id, l.label]));
  const plansById = new Map(), measured = new Set(), external = new Set(), observations = new Map(), votes = new Map();
  const cohortTypes = new Map(catalog.results.cohorts.map(c => [c.id, c.evidence]));
  for (const plan of catalog.test_plans || []) for (const id of plan.candidate_ids) {
    if (!plansById.has(id)) plansById.set(id, []);
    plansById.get(id).push(plan);
  }
  for (const o of catalog.results.observations) {
    const key = o.cohort_id + '\\0' + o.candidate_id;
    if (!observations.has(key)) observations.set(key, o);
    if (cohortTypes.get(o.cohort_id) === 'atlas_measured') measured.add(o.candidate_id);
    if (cohortTypes.get(o.cohort_id) === 'external_reported') external.add(o.candidate_id);
  }
  for (const vote of catalog.community.ratings) {
    const key = vote.candidate_id + '\\0' + vote.track;
    if (!votes.has(key)) votes.set(key, []);
    votes.get(key).push(vote);
  }
  const records = new Map(catalog.entries.map(e => [e.id, {
    text: [e.name, e.summary, e.category, e.kind, e.url, e.paper_url || '', e.repo || '', e.latest_signal || '', ...e.tags,
      e.evaluation.track, ...(e.layers || []).map(id => layerLabels.get(id) || id),
      ...e.sources.flatMap(s => [s.title, s.url]), ...(plansById.get(e.id) || []).map(p => p.title)].join(' ').toLocaleLowerCase(),
    date: publishedDate(e), name: e.name.toLocaleLowerCase(),
  }]));
  catalogIndexes.set(catalog, {plansById, measured, external, observations, votes, records});
  return catalog;
}
export function publisherReportedFor(entry, catalog) {
  const index = catalogIndexes.get(catalog);
  return index ? index.external.has(entry.id) : catalog.results.observations.some(o => o.candidate_id === entry.id &&
    catalog.results.cohorts.some(c => c.id === o.cohort_id && c.evidence === 'external_reported'));
}
"""
    s=replace_checked(s,anchor,index+'\n'+anchor)
    s=replace_checked(s,"const votes = catalog.community.ratings.filter(r => r.candidate_id === entry.id && r.track === track);","const indexed = catalogIndexes.get(catalog);\n  const votes = indexed ? indexed.votes.get(entry.id + '\\0' + track) || [] : catalog.community.ratings.filter(r => r.candidate_id === entry.id && r.track === track);")
    s=replace_checked(s,"return catalog.results.observations.find(o => o.candidate_id === entry.id && o.cohort_id === cohort.id) || null;","const indexed = catalogIndexes.get(catalog);\n  return (indexed ? indexed.observations.get(cohort.id + '\\0' + entry.id) : catalog.results.observations.find(o => o.candidate_id === entry.id && o.cohort_id === cohort.id)) || null;")
    s=replace_checked(s,"  return catalog.results.observations.some(o => o.candidate_id === entry.id &&\n", "  const indexed = catalogIndexes.get(catalog);\n  if (indexed) return indexed.measured.has(entry.id) ? 'measured' : 'candidate';\n  return catalog.results.observations.some(o => o.candidate_id === entry.id &&\n",1)
    s=replace_checked(s,"return (catalog.test_plans || []).filter(plan => plan.candidate_ids.includes(entry.id));","const indexed = catalogIndexes.get(catalog);\n  return indexed ? indexed.plansById.get(entry.id) || [] : (catalog.test_plans || []).filter(plan => plan.candidate_ids.includes(entry.id));")
    s=replace_checked(s,"  const terms = state.q.toLocaleLowerCase()", "  const indexed = catalogIndexes.get(catalog);\n  const terms = state.q.toLocaleLowerCase()")
    s=replace_checked(s,"    const text = [e.name,", "    if (!terms.length) return true;\n    const text = indexed ? indexed.records.get(e.id).text : [e.name,")
    s=replace_checked(s,"if (state.sort === 'recent') return publishedDate(e) || null;","if (state.sort === 'recent') return (indexed ? indexed.records.get(e.id).date : publishedDate(e)) || null;")
    s=replace_checked(s,"return e.name.toLocaleLowerCase();","return indexed ? indexed.records.get(e.id).name : e.name.toLocaleLowerCase();")
    s=replace_checked(s,"  entries.sort((a, b) => {\n    const av = value(a), bv = value(b);","  const values = new Map(entries.map(e => [e.id, value(e)]));\n  entries.sort((a, b) => {\n    const av = values.get(a.id), bv = values.get(b.id);")
    assert 'prepareCatalog' in s
    return s


def upgrade_index(s):
    s=replace_checked(s,'testPlanFor, plansForCandidate, buildTestPlanProposal}', 'testPlanFor, plansForCandidate, buildTestPlanProposal, prepareCatalog, publisherReportedFor, PAGE_SIZE}')
    s=replace_checked(s,'  function shareURL(){','  function parseView(query=""){const view=parseState(query), params=new URLSearchParams(query);return {...view,batch:params.get("batch")==="1" || view.page>1,candidate:params.get("candidate")||""};}\n  function encodeView(view){const p=new URLSearchParams(encodeState(view));if(view.batch)p.set("batch","1");if(view.candidate)p.set("candidate",view.candidate);return p.toString();}\n  function shareURL(){')
    s=replace_checked(s,'encodeState(state)||"q="','encodeView(state)||"q="')
    s=replace_checked(s,'state=parseState(href.split("#")[0]);','state=parseView(href.split("#")[0]);')
    s=replace_checked(s,'let state = parseState(route.includes', 'let state = parseView(route.includes')
    s=replace_checked(s,'function compact(number) { return new Intl.NumberFormat(\'en\', {notation: \'compact\', maximumFractionDigits: 1}).format(number); }','const compactFormatter=new Intl.NumberFormat(\'en\', {notation: \'compact\', maximumFractionDigits: 1});\nfunction compact(number) { return compactFormatter.format(number); }')
    s=replace_checked(s,'function dateLabel(date) {','const dateFormatter=new Intl.DateTimeFormat(\'en\', {day: \'numeric\', month: \'short\', year: \'numeric\', timeZone: \'UTC\'});\nfunction dateLabel(date) {')
    s=replace_checked(s,"new Intl.DateTimeFormat('en', {day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC'}).format(d)","dateFormatter.format(d)")
    s=replace_checked(s,"...(resetPage ? {page: 1} : {})","...(resetPage ? {page: 1, candidate: ''} : {})")
    s=replace_checked(s,"const publisherReported = catalog.results.observations.some(o => o.candidate_id === entry.id &&\n    catalog.results.cohorts.some(c => c.id === o.cohort_id && c.evidence === 'external_reported'));","const publisherReported = publisherReportedFor(entry, catalog);")
    s=replace_checked(s,"const query = encodeState(state);","const query = encodeView(state);")
    s=replace_checked(s,"  state.page = visibleQuery.page;","  state.page = state.batch ? visibleQuery.page : 1;\n  if(state.candidate && !visibleQuery.entries.some(e=>e.id===state.candidate)) state.candidate='';\n  if(state.candidate && state.batch){state.page=Math.floor(visibleQuery.entries.findIndex(e=>e.id===state.candidate)/PAGE_SIZE)+1;visibleQuery=queryCatalog(catalog,state);}")
    s=replace_checked(s,"  else $('results').replaceChildren(...visibleQuery.visible.map((entry, index) => card(entry, (visibleQuery.page - 1) * 24 + index)));","  else { const rows=state.batch?visibleQuery.visible:visibleQuery.entries; $('results').replaceChildren(...rows.map((entry,index)=>cachedCard(entry,(state.batch?(visibleQuery.page-1)*PAGE_SIZE:0)+index))); }\n  renderDiscovery();\n  if(state.candidate && state.candidate!==focusedCandidate){focusedCandidate=state.candidate;const target=cardCache.get(state.candidate);if(target?.isConnected){target.querySelector('details').open=true;target.classList.add('current-record');target.querySelector('summary').focus({preventScroll:true});target.scrollIntoView({block:'nearest'});}}\n  if(!state.candidate)focusedCandidate='';")
    s=replace_checked(s,"  $('previous').disabled = state.page <= 1; $('next').disabled = state.page >= visibleQuery.pages;\n  $('page-label').textContent = 'Page ' + state.page + ' of ' + visibleQuery.pages;","  $('previous').disabled = state.page <= 1; $('next').disabled = state.page >= visibleQuery.pages;\n  $('previous').hidden = $('next').hidden = !state.batch; $('batch-mode').setAttribute('aria-pressed',String(state.batch));\n  $('batch-mode').textContent=state.batch?'Show all results':'Browse 24 at a time';\n  $('page-label').textContent = state.batch ? 'Page ' + state.page + ' of ' + visibleQuery.pages : 'All '+visibleQuery.total+' results shown';")
    s=replace_checked(s,"state = parseState(''); render();","state = parseView(''); render();")
    s=replace_checked(s,"  $('search').addEventListener('input',","  $('search').parentElement.hidden=false;\n  $('batch-mode').addEventListener('click',()=>setState({batch:!state.batch,page:1,candidate:''},false));\n  $('wave-drop').addEventListener('click',()=>{waveOffset+=6;renderDiscovery();});\n  $('pulse-toggle').addEventListener('click',()=>{const panel=$('pulse-fields');panel.hidden=!panel.hidden;$('pulse-toggle').setAttribute('aria-expanded',String(!panel.hidden));if(!panel.hidden)renderDiscovery();});\n  root.addEventListener('keydown',e=>{if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();$('search').focus();}},{signal:lifetime.signal});\n  $('search').addEventListener('input',")
    s=replace_checked(s,"    catalog = await response.json(); if(disposed)return;","    catalog = await response.json(); if(disposed)return;")
    s=replace_checked(s,"    if (catalog.schema_version !== 1 || !Array.isArray(catalog.entries)) throw new Error('Unsupported catalog format');","    if (catalog.schema_version !== 1 || !Array.isArray(catalog.entries)) throw new Error('Unsupported catalog format');\n    prepareCatalog(catalog);")
    s=replace_checked(s,"const next=parseState(value.includes","const next=parseView(value.includes").replace("if(encodeState(next)!==encodeState(state))","if(encodeView(next)!==encodeView(state))").replace("return {query:encodeState(state),shortlist:","return {query:encodeView(state),shortlist:")
    # Use non-animated real record wave, count/category drill-down, and removable filter chips.
    anchor="let visibleQuery;"
    insert="""let waveOffset=0, focusedCandidate='', cachedScope='';
const cardCache=new Map();
const discovery=element('section',{class:'discovery-current','aria-label':'Research discovery'},
  element('div',{class:'discovery-head'},element('strong',{},'Discovery current'),element('small',{},'Real candidates · open evidence'),
    element('button',{id:'wave-drop',class:'button secondary',type:'button'},'Drop ↻'),
    element('button',{id:'pulse-toggle',class:'button secondary',type:'button','aria-expanded':'false','aria-controls':'pulse-fields'},'Pulse')),
  element('div',{id:'wave-links',class:'wave-links','aria-live':'polite'}),
  element('div',{id:'pulse-fields',class:'pulse-fields',hidden:''}),
  element('div',{id:'filter-chips',class:'filter-chips','aria-label':'Active filters'}));
$('catalog').querySelector('.search-row').after(discovery);
$('catalog').querySelector('.pagination').prepend(element('button',{id:'batch-mode',class:'button secondary',type:'button','aria-pressed':'false'},'Browse 24 at a time'));
function cachedCard(entry,index){
  const scope=[state.sort,state.cohort,state.track].join('\\0');
  if(scope!==cachedScope){cardCache.clear();cachedScope=scope;focusedCandidate='';}
  let node=cardCache.get(entry.id);
  if(!node){node=card(entry,index);cardCache.set(entry.id,node);}
  if(['measured','external'].includes(state.sort))node.querySelector('.entry-icon').textContent=String(index+1).padStart(2,'0');
  node.querySelector('input[type=checkbox]').checked=shortlist.includes(entry.id);
  node.classList.toggle('current-record',state.candidate===entry.id);
  return node;
}
function renderDiscovery(){
  const entries=visibleQuery.entries, links=$('wave-links');
  const count=Math.min(6,entries.length);
  links.replaceChildren(...Array.from({length:count},(_,i)=>{
    const e=entries[(waveOffset+i)%entries.length];
    const target={...state,candidate:e.id};
    return element('a',{href:'#research?'+encodeView(target),class:'wave-link','data-wave-candidate':e.id,
      onclick:event=>{event.preventDefault();event.stopPropagation();setState({candidate:e.id},false);}},e.name);
  }));
  $('wave-drop').disabled=entries.length<=6;
  const pulse=$('pulse-fields');
  if(!pulse.hidden){const counts=new Map();for(const e of entries)counts.set(e.category,(counts.get(e.category)||0)+1);
    pulse.replaceChildren(...catalog.categories.filter(c=>counts.has(c.id)).map(c=>element('button',{type:'button',class:'pulse-tile','data-pulse-category':c.id,onclick:()=>setState({category:c.id})},
      element('span',{},c.label),element('strong',{},String(counts.get(c.id))))));}
  const fields=['q','category','layer','kind','maturity','evidence','year','track','plan','cohort'];
  $('filter-chips').replaceChildren(...fields.filter(k=>state[k]).map(k=>element('button',{type:'button',class:'filter-chip','data-filter-chip':k,'aria-label':'Remove '+k+' filter',onclick:()=>setState({[k]:''})},
    (k==='category'?categoryLabel(state[k]):k==='layer'?layerLabel(state[k]):k==='track'?trackLabel(state[k]):k==='plan'?testPlanFor(catalog,state[k])?.title||state[k]:k==='cohort'?cohortFor(catalog,state)?.label||state[k]:state[k])+' ×')));
}
"""
    assert anchor in s;s=replace_checked(s,anchor,anchor+'\n'+insert)
    # Existing root listener is cleaned on unmount; don't intercept the wave link after stopPropagation.
    s=replace_checked(s,'root.getElementById(href.slice(1))?.scrollIntoView?.({block:"start"});}});','root.getElementById(href.slice(1))?.scrollIntoView?.({block:"start"});}},{signal:lifetime.signal});')
    assert 'prepareCatalog(catalog)' in s and 'renderDiscovery();' in s
    return s


def upgrade_style(s):
    return s + '\n/* Compact teal research workbench; all rows remain present, paint only as needed. */\nmain{padding-top:18px}.hero h1{font-size:clamp(24px,3vw,36px);letter-spacing:-1px;line-height:1.12;margin:8px 0}.hero h1 br{display:none}.hero h1 span::before{content:" "}.hero-bottom{align-items:center;gap:14px}.hero-bottom p{font-size:12px;line-height:1.5}.stats{padding:9px 0;margin:10px 0 0}.stats dd{font-size:23px}.catalog{padding-top:14px}.section-heading{margin-bottom:8px}.section-heading .eyebrow{margin-bottom:1px}.section-heading h2{font-size:21px}.filters{gap:6px;margin:9px 0}.plan-control{margin-bottom:8px}.sort-row{padding:8px 0}.evidence-note{padding:8px 10px;margin-bottom:8px}.sidebar{padding-top:17px}.sidebar-title{margin-top:14px}.nav-button{padding:7px 9px;margin-bottom:2px}.sidebar-note{margin-top:18px}.results{gap:6px}.research-card{content-visibility:auto;contain-intrinsic-size:auto 128px}.research-card:focus-within,.research-card.current-record{content-visibility:visible}.research-card.current-record{border-color:var(--teal);box-shadow:inset 3px 0 var(--teal)}.card-main{padding:10px 12px;gap:10px}.card-summary{margin:4px 0 6px;line-height:1.5}.card-detail summary{padding-block:5px}.discovery-current{border:1px solid var(--line);border-radius:8px;padding:8px 10px;margin:8px 0;background:var(--white);min-width:0}.discovery-head{display:flex;align-items:center;gap:7px;flex-wrap:wrap}.discovery-head strong{font-size:12px;color:var(--teal)}.discovery-head small{font-size:10px;color:var(--muted);margin-right:auto}.discovery-head .button{min-height:26px;padding:3px 8px}.wave-links{display:flex;flex-wrap:wrap;gap:5px;margin:7px 0 2px}.wave-link{display:inline-flex;align-items:center;gap:5px;border:1px solid var(--line);border-radius:20px;padding:3px 9px;font-size:11px;line-height:1.4;max-width:100%;overflow-wrap:anywhere;color:var(--ink);background:var(--paper)}.wave-link::before{content:"";width:6px;height:6px;flex:none;transform:rotate(-45deg);border-radius:60% 40% 65% 30%;background:var(--teal);box-shadow:0 0 7px color-mix(in srgb,var(--teal) 45%,transparent)}.wave-link:hover,.wave-link:focus-visible{border-color:var(--teal);color:var(--teal);text-decoration:none}.pulse-fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(115px,1fr));gap:5px;margin-top:7px}.pulse-tile,.filter-chip{border:1px solid var(--line);border-radius:5px;background:var(--paper);color:var(--ink);font-size:10px;padding:4px 7px}.pulse-tile{display:flex;justify-content:space-between;align-items:center;gap:5px;text-align:left}.pulse-tile strong{color:var(--teal);font-variant-numeric:tabular-nums}.pulse-tile:hover,.filter-chip:hover{border-color:var(--teal)}.filter-chips{display:flex;gap:5px;flex-wrap:wrap}.filter-chips:not(:empty){margin-top:7px}.pagination{gap:6px;flex-wrap:wrap;margin:12px 0}.search-field input{padding:7px 0}.filter-chip{overflow-wrap:anywhere;max-width:100%}\n@media(prefers-reduced-motion:no-preference){.wave-link{transition:transform .14s,border-color .14s}.wave-link:hover{transform:translateY(-2px)}}\n@media(max-width:760px){main{padding-top:12px}.hero h1{font-size:24px}.hero-top{flex-direction:row;align-items:center;flex-wrap:wrap}.hero-bottom .text-link{margin-top:4px}.stats dd{font-size:20px}.discovery-head small{flex:1 0 45%}.card-main{padding:9px}.research-card{contain-intrinsic-size:auto 170px}.wave-link{font-size:10px}}\n@media print{.discovery-current{display:none}.research-card{content-visibility:visible;contain-intrinsic-size:none}}\n' + '/* Midnight / graphite instrument research collection, local Athena host themes. */\n:host([data-theme="dark"]){--ink:#f4f1e8;--muted:#b7b2a4;--paper:#111110;--white:#191917;--line:#34332e;--teal:#ffad73;--teal-dark:#ffad73;--mint:#382c23;--orange:#f4cd78;--amber:#443520;--nav:#302820;--sidebar:#171714;--hover:#29251f;--accent-ink:#27170d;--note:#29251f;--note-ink:#e7dfcf;--badge:#24231f;font-family:"Segoe UI",system-ui,sans-serif}\n:host([data-theme="light"]){--ink:#25231e;--muted:#625e53;--paper:#f5f2ea;--white:#fffdf7;--line:#cfc8ba;--teal:#963c13;--teal-dark:#963c13;--mint:#f1e5d6;--orange:#825500;--amber:#f6e5c2;--nav:#e9e5db}\n:host([data-theme="light"]) .sidebar{background:var(--paper)}:host([data-theme="light"]) .research-card,:host([data-theme="light"]) .comparison-card{background:var(--white)}\n:host{--radius:5px}.shell{grid-template-columns:200px minmax(0,1fr)}.sidebar{padding-top:14px;gap:0}.nav-button{border-radius:4px}\nmain{padding:14px 24px 0}.hero h1{font-size:clamp(26px,2.8vw,35px);font-weight:750;letter-spacing:-.045em}.hero-bottom p{font-size:12.5px;line-height:1.5}.stats{border-top:1px solid var(--line);border-bottom:1px solid var(--line)}.stats dd{font-family:ui-monospace,Consolas,monospace;font-size:22px;letter-spacing:-.045em}\n:host([data-theme="dark"]) .stats dd{color:var(--teal)}.sidebar .eyebrow,.snapshot,.wave-link,.discovery-head{font-family:ui-monospace,Consolas,monospace}\n.research-card,.comparison-card,.layer-guide,.evidence-note,.plan-guide,.search-field,.filters select,.plan-control select,.cohort-control select,dialog,.discovery-current{border-radius:5px;box-shadow:none}.research-card{border-radius:8px}\n.card-main{padding:9px 11px;gap:9px}.entry-icon{width:32px;height:32px;border-radius:3px}.research-card.current-record{box-shadow:inset 3px 0 var(--teal)}.research-card:hover{border-color:var(--teal)}\n:host([data-theme="dark"]) .button.primary:hover{background:#ffd0ae;color:var(--accent-ink)}\n.discovery-current{background:var(--white);padding:7px 9px}.wave-link{position:relative;display:inline-flex;gap:5px;align-items:center;border-radius:4px 4px 7px 7px;padding:5px 8px;color:var(--ink);background:var(--white);border:1px solid var(--line)}\n.wave-link::before{content:"";display:inline-block;width:7px;height:9px;background:var(--teal);border-radius:7px 7px 7px 1px;transform:rotate(-45deg);flex-shrink:0}\n.wave-link:hover{border-color:var(--teal);color:var(--teal)}.wave-link:focus-visible{outline-color:var(--teal)}\n.wave-link{animation:midnightDrop .43s cubic-bezier(.19,.86,.27,1.2) both}\n@keyframes midnightDrop{0%{opacity:.15;transform:translateY(-14px) scale(.94)}60%{opacity:1;transform:translateY(3px)}100%{opacity:1;transform:none}}\n@media(max-width:760px){.shell{display:block}.sidebar{padding:10px 14px}main{padding:12px 14px 0}.hero h1{font-size:25px}.card-main{padding:9px}.wave-link{font-size:10px}}\n@media(prefers-reduced-motion:reduce){.wave-link{animation:none!important;transition:none!important}}\n\n.wave-link:nth-child(2n){animation-delay:35ms}.wave-link:nth-child(3n){animation-delay:65ms}.wave-links{border-bottom:1px solid var(--teal);background:linear-gradient(0deg,color-mix(in srgb,var(--teal) 10%,transparent),transparent 55%);padding-bottom:5px}\n'
