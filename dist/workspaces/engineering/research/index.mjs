import {parseState, encodeState, queryCatalog, repositorySignal, communityScore, publishedDate,
  evidenceFor, cohortFor, measurement, exportCSV, safeURL, ratingURL, COMMUNITY_PRIOR, publicationYearMatches,
  testPlanFor, plansForCandidate, buildTestPlanProposal, prepareCatalog, publisherReportedFor, PAGE_SIZE} from './explorer-core.mjs';


export async function mount({container,search,theme="dark",notify:hostNotify,navigate,state:initialState,route="",signal:outerSignal}={}){

  if (!container?.attachShadow) throw new TypeError('A workspace container is required');
  const root=container.shadowRoot || container.attachShadow({mode:'open'});
  const lifetime=new AbortController(), cleanups=[], timeouts=new Set(), objectURLs=new Set();
  let disposed=false;
  const setTimeout=(fn,ms)=>{const id=globalThis.setTimeout(()=>{timeouts.delete(id);if(!disposed)fn();},ms);timeouts.add(id);return id;};
  const clearTimeout=id=>{timeouts.delete(id);globalThis.clearTimeout(id);};
  const createObjectURL=blob=>{const url=URL.createObjectURL(blob);objectURLs.add(url);return url;};
  const revokeObjectURL=url=>{objectURLs.delete(url);URL.revokeObjectURL(url);};
  function unmount(){if(disposed)return;disposed=true;lifetime.abort();for(const cleanup of cleanups.splice(0)){try{cleanup();}catch{}}for(const id of timeouts)globalThis.clearTimeout(id);timeouts.clear();for(const url of objectURLs)URL.revokeObjectURL(url);objectURLs.clear();root.replaceChildren();outerSignal?.removeEventListener('abort',unmount);}
  function setTheme(value){container.dataset.theme=value==='light'?'light':'dark';}
  outerSignal?.addEventListener('abort',unmount,{once:true});
  if(outerSignal?.aborted){unmount();return {unmount,setTheme,setSearch(){},exportState(){return null;},ready:false};}
  root.innerHTML="\n  <a class=\"skip\" href=\"#catalog\">Skip to research catalog</a>\n  \n  <div class=\"shell\">\n    <aside class=\"sidebar\" aria-label=\"Research categories\">\n      <p class=\"eyebrow\">EXPLORE ATHENA</p>\n      <button class=\"nav-button active\" id=\"all-categories\" type=\"button\" aria-pressed=\"true\"><span>All research</span><span id=\"all-count\" class=\"nav-count\">\u2014</span></button>\n      <h2 class=\"sidebar-title\">FIELDS OF RESEARCH</h2>\n      <div id=\"category-list\" class=\"category-list\"></div>\n      <div class=\"sidebar-note\"><span class=\"status-dot\"></span><strong>Evidence before adoption.</strong><p>Discover a candidate. Define a fair test. Keep the result, including the failures.</p><a href=\"https://github.com/Herbertofury/Athena/blob/main/engineering/docs/research-explorer.md\">How this works <span aria-hidden=\"true\">\u2197</span></a></div>\n      <a class=\"sidebar-link\" href=\"https://github.com/Herbertofury/Athena/blob/main/engineering/docs/research-test-queue.md\">Open the test queue <span aria-hidden=\"true\">\u2197</span></a>\n    </aside>\n    <main id=\"app\" data-catalog=\"catalog.json\">\n      <section class=\"hero\" aria-labelledby=\"page-title\">\n        <div class=\"hero-top\"><p class=\"eyebrow\">CURATED DISCOVERY / REPRODUCIBLE DECISIONS</p><span class=\"snapshot\" id=\"snapshot\">Research snapshot</span></div>\n        <h1 id=\"page-title\">Find what\u2019s next.<br><span>Prove what\u2019s better.</span></h1>\n        <div class=\"hero-bottom\"><p>Explore tools, languages, papers and methods across the stack. Choose a layer for a focused shortlist and the test it must pass.</p><a class=\"text-link\" href=\"#methodology\">Read the ranking rules <span aria-hidden=\"true\">\u2193</span></a></div>\n        <dl class=\"stats\" id=\"stats\"><div><dt>Candidates</dt><dd>\u2014</dd></div><div><dt>Primary URLs</dt><dd>\u2014</dd></div><div><dt>2026 publications</dt><dd>\u2014</dd></div><div><dt>Measured candidates</dt><dd>\u2014</dd></div></dl>\n      </section>\n      <section id=\"catalog\" class=\"catalog\" aria-labelledby=\"catalog-heading\">\n        <div class=\"section-heading\"><div><p class=\"eyebrow\">THE RESEARCH INDEX</p><h2 id=\"catalog-heading\">Explore the catalog</h2></div><button type=\"button\" class=\"button secondary\" id=\"compare-open\">Compare shortlist <span id=\"shortlist-count\">0</span></button></div>\n        <div class=\"search-row\"><label class=\"search-field\" hidden><span aria-hidden=\"true\">\u2315</span><span class=\"sr-only\">Search research</span><input id=\"search\" type=\"search\" aria-label=\"Search research\" placeholder=\"Search projects, papers, techniques, source domains\u2026\" autocomplete=\"off\" maxlength=\"300\"></label><button type=\"button\" id=\"reset\" class=\"button secondary\">Reset filters</button></div>\n        <div class=\"filters\">\n          <label>Stack layer<select id=\"layer\"><option value=\"\">All stack layers</option></select></label>\n          <label>Type<select id=\"kind\"><option value=\"\">All types</option></select></label>\n          <label>Maturity<select id=\"maturity\"><option value=\"\">All stages</option><option value=\"established\">Established</option><option value=\"emerging\">Emerging</option><option value=\"experimental\">Experimental</option></select></label>\n          <label>Evidence<select id=\"evidence\"><option value=\"\">All evidence</option><option value=\"candidate\">Research candidate</option><option value=\"measured\">Atlas measurement</option></select></label>\n          <label>Publication<select id=\"year\"><option value=\"\">Any date / unknown</option><option value=\"2026\">Published in 2026</option></select></label>\n          <label>Evaluation track<select id=\"track\"><option value=\"\">All tracks</option></select></label>\n        </div>\n        <div class=\"plan-control\"><label for=\"plan\">Planned comparison<select id=\"plan\"><option value=\"\">All candidates / no plan selected</option></select></label><p id=\"plan-summary\">Browse the shared test queue.</p></div>\n        <section id=\"layer-guide\" class=\"layer-guide\" aria-label=\"Stack layer decision guide\" hidden></section>\n        <section id=\"plan-guide\" class=\"plan-guide\" aria-label=\"Planned comparison protocol\" hidden></section>\n        <div class=\"sort-row\"><span id=\"result-count\" role=\"status\" aria-live=\"polite\">Loading the source-backed catalog\u2026</span><div class=\"sort-actions\"><label class=\"sort-label\">Order by<select id=\"sort\"><option value=\"priority\">Test priority</option><option value=\"name\">Name A\u2013Z</option><option value=\"stars\">GitHub stars \u2193</option><option value=\"recent\">Publication date \u2193</option><option value=\"community\">Community rating \u2193</option><option value=\"external\">Published benchmark</option><option value=\"measured\">Atlas measurement</option></select></label><button type=\"button\" id=\"export\" class=\"button quiet\">Export CSV <span aria-hidden=\"true\">\u2193</span></button><button type=\"button\" id=\"share\" class=\"button quiet\">Copy view link</button></div></div>\n        <div id=\"cohort-control\" class=\"cohort-control\" hidden><label>Comparable benchmark cohort<select id=\"cohort\"><option value=\"\">Choose a cohort</option></select></label></div>\n        <div class=\"evidence-note\" id=\"ranking-note\"><span class=\"note-icon\" aria-hidden=\"true\">i</span><p>Test priority is an editorial queue. It is not a performance ranking.</p></div>\n        <div id=\"results\" class=\"results\" aria-live=\"off\"></div>\n        <nav class=\"pagination\" aria-label=\"Catalog pages\"><button type=\"button\" id=\"previous\" class=\"button secondary\">\u2190 Previous</button><span id=\"page-label\"></span><button type=\"button\" id=\"next\" class=\"button secondary\">Next \u2192</button></nav>\n        <noscript><p>This interactive explorer needs JavaScript. Read the <a href=\"https://github.com/Herbertofury/Athena/blob/main/engineering/docs/research-catalog.md\">complete research catalog in Markdown</a> instead.</p></noscript>\n      </section>\n      <section id=\"methodology\" class=\"methodology\" aria-labelledby=\"method-title\">\n        <p class=\"eyebrow\">HOW TO READ THE SIGNALS</p><h2 id=\"method-title\">A ranking is only as useful as its evidence.</h2>\n        <div class=\"method-grid\"><article><span class=\"method-number\">01</span><h3>Discover</h3><p>Stars show attention. Release notes show change. Papers propose ideas. These help decide what deserves a test.</p></article><article><span class=\"method-number\">02</span><h3>Compare fairly</h3><p>User reports stay within a track. Published results stay within a benchmark version and protocol. Missing evidence stays missing.</p></article><article><span class=\"method-number\">03</span><h3>Verify locally</h3><p>Keep the workload, complete outputs and constraints fixed. Retain raw results, regressions and failures before choosing a winner.</p></article></div>\n        <a class=\"text-link\" href=\"https://github.com/Herbertofury/Athena/blob/main/engineering/docs/research-explorer.md\">Full methodology, data contracts and contribution guide <span aria-hidden=\"true\">\u2197</span></a>\n      </section>\n      <footer><span>ATHENA / OPEN RESEARCH</span><p>Shortlists stay in this browser. Ratings are submitted through public GitHub issues for review. No account keys or private data are needed to browse.</p><a href=\"https://github.com/Herbertofury/Athena/blob/main/engineering/data/research-catalog.json\">Download source data \u2197</a></footer>\n    </main>\n  </div>\n  <dialog id=\"compare-dialog\" aria-labelledby=\"compare-title\"><div class=\"dialog-header\"><div><p class=\"eyebrow\">YOUR RESEARCH SHORTLIST</p><h2 id=\"compare-title\">Compare candidates</h2></div><button type=\"button\" id=\"compare-close\" class=\"button secondary\">Close \u2715</button></div><p id=\"comparison-note\"></p><div id=\"comparison-cards\" class=\"comparison-cards\"></div><div class=\"dialog-actions\"><button type=\"button\" id=\"shortlist-export\" class=\"button primary\">Export test plan</button><button type=\"button\" id=\"shortlist-clear\" class=\"button secondary\">Clear shortlist</button></div></dialog>\n  <div id=\"toast\" class=\"toast\" role=\"status\" aria-live=\"polite\" hidden></div>\n  \n";const sheet=document.createElement("link");sheet.rel="stylesheet";sheet.href=new URL("./style.css",import.meta.url).href;root.prepend(sheet);setTheme(theme);
  function parseView(query=""){const view=parseState(query), params=new URLSearchParams(query);return {...view,batch:params.get("batch")==="1" || view.page>1,candidate:params.get("candidate")||""};}
  function encodeView(view){const p=new URLSearchParams(encodeState(view));if(view.batch)p.set("batch","1");if(view.candidate)p.set("candidate",view.candidate);return p.toString();}
  function shareURL(){const url=new URL(globalThis.location.href);url.hash="research?"+(encodeView(state)||"q=");return url.href;}
  root.addEventListener("click",e=>{const a=e.target.closest?.("a[href]");if(!a)return;const href=a.getAttribute("href");if(href.startsWith("?")){e.preventDefault();state=parseView(href.split("#")[0]);render();}else if(href.startsWith("#")){e.preventDefault();root.getElementById(href.slice(1))?.scrollIntoView?.({block:"start"});}},{signal:lifetime.signal});
const $ = id => root.getElementById(id);
const REPO = 'https://github.com/Herbertofury/Athena';
const sourceGuides = [
  {
    title: 'Software comparison references',
    revision: 'cc5690a31637c8b04e2aea6c4a55463e20643a2d',
    directory: 'rammcodes-tool-references-2026-11-21',
    summary: 'Compare evidence traceability, clean-room feature behavior, owned-component porting and profile-first optimization. Upstream descriptions are not Athena test results.',
    topics: [
      ['REA', 'https://rea.tools/', 'Reverse Engineer Anything'],
      ['Craft Anything', 'https://github.com/storytold/craft-anything'],
      ['rust-anything', 'https://github.com/erkamyaman/rust-anything'],
      ['fast-anything', 'https://github.com/EL4CTEO/fast-anything'],
    ],
  },
  {
    title: 'UI design reference comparison',
    revision: '605d95155b3bd3ba40a36bea9fc215eef020e436',
    directory: 'ui-reference-comparison-2026-11-21',
    summary: 'Study hierarchy, design critique, restrained texture and component states. Keep the existing brand; check contrast, keyboard focus and reduced motion before changing a screen.',
    topics: [
      ['UberDesigner', 'https://uberdesigner.ai/', 'Haelith, Haelith Landing'],
      ['Unslop', 'https://github.com/heydamir/unslop'],
      ['Grainient Supply', 'https://grainient.supply/', 'Gradient Supply'],
      ['HorizonX', 'https://horizonx.so/', 'Horizon X'],
      ['Cue Design', 'https://www.cuedesign.space/', 'Cuedesign'],
    ],
  },
];
const references = element('details', {id: 'source-reference-guides', class: 'layer-guide'},
  element('summary', {}, 'Source reference guides'),
  element('p', {}, 'Published source notes only. No benchmark ranking, comparison shortlist or software installation. Outward links open only when chosen.'),
  element('p', {id: 'source-reference-count', role: 'status', 'aria-live': 'polite'}),
  element('ul', {id: 'source-reference-results'}));
$('catalog').querySelector('.search-row').after(references);

const referenceTokens = value => String(value).normalize('NFKC').toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
let previousReferenceQuery;
function renderReferenceGuides(query) {
  if (previousReferenceQuery === query) return;
  previousReferenceQuery = query;
  const tokens = referenceTokens(query);
  const matches = sourceGuides.filter(guide => {
    const searchable = referenceTokens([guide.title, guide.summary, ...guide.topics.flatMap(([name, , aliases]) => [name, aliases])].join(' '));
    return tokens.every(token => searchable.some(value => value.includes(token)));
  });
  if (tokens.length && matches.length) references.open = true;
  $('source-reference-count').textContent = matches.length
    ? matches.length + ' source reference guide' + (matches.length === 1 ? '' : 's')
    : 'No source reference guide matches this search.';
  $('source-reference-results').replaceChildren(...matches.map(guide => {
    const target = REPO + '/blob/' + guide.revision + '/research/' + guide.directory + '/README.md';
    const names = guide.topics.flatMap(([name, url], i) => i ? [' · ', link(name, url)] : [link(name, url)]);
    return element('li', {class: 'reference-guide'},
      element('h3', {}, link(guide.title, target)), element('p', {}, guide.summary), element('p', {}, ...names));
  }));
}
let catalog,loaded=false;
let state = parseView(route.includes('?')?route.slice(route.indexOf('?')+1):typeof initialState==='string'?initialState:initialState?.query||'');
if(search!==undefined)state.q=String(search).slice(0,300);
renderReferenceGuides(state.q);
let shortlist = [];
let visibleQuery;
let waveOffset=0, focusedCandidate='', cachedScope='';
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
  const scope=[state.sort,state.cohort,state.track].join('\0');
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

let toastTimer;

function element(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attributes)) {
    if (key === 'class') node.className = value;
    else if (key === 'text') node.textContent = value;
    else if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else if (value !== null && value !== undefined) node.setAttribute(key, String(value));
  }
  for (const child of children.flat(Infinity)) if (child !== null && child !== undefined) node.append(child);
  return node;
}

function link(text, url, className = '') {
  const href = safeURL(url);
  return href ? element('a', {href, class: className, target: '_blank', rel: 'noopener noreferrer'}, text) : element('span', {}, text);
}

function evidenceLink(label, record) {
  const anchor = link(label, record.source_url), provenance = record.source_provenance;
  if (!provenance) return anchor;
  anchor.setAttribute('title', 'Byte-identical preserved evidence. Original: ' + provenance.original_url + ' · SHA-256 ' + provenance.sha256);
  anchor.setAttribute('data-preserved-sha256', provenance.sha256);
  return element('span', {class: 'evidence-source'}, anchor,
    element('small', {}, ' · Exact Athena copy; original Atlas evidence ' + provenance.original_revision.slice(0, 7)));
}


const dateFormatter=new Intl.DateTimeFormat('en', {day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC'});
function dateLabel(date) {
  if (!date) return 'Date not reported';
  const d = new Date(date.length === 10 ? date + 'T12:00:00Z' : date);
  return Number.isNaN(d.valueOf()) ? 'Date not reported' : dateFormatter.format(d);
}

const compactFormatter=new Intl.NumberFormat('en', {notation: 'compact', maximumFractionDigits: 1});
function compact(number) { return compactFormatter.format(number); }
function title(text) { return text.replaceAll('-', ' ').replace(/\b\w/g, c => c.toUpperCase()); }
function trackLabel(id) { return catalog.tracks.find(t => t.id === id)?.label || title(id); }
function categoryLabel(id) { return catalog.categories.find(t => t.id === id)?.label || title(id); }
function layerLabel(id) { return (catalog.layers || []).find(layer => layer.id === id)?.label || title(id); }

function planLink(plan) {
  return element('a', {href: '?' + encodeState({...parseState(''), plan: plan.id}) + '#catalog'}, plan.title);
}

function notify(message) {
  if(hostNotify){hostNotify(message);return;}
  $('toast').textContent = message;
  $('toast').hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { $('toast').hidden = true; }, 4000);
}

function setState(change, resetPage = true) {
  state = {...state, ...change, ...(resetPage ? {page: 1, candidate: ''} : {})};
  render();
}

function saveShortlist() {
  try { localStorage.setItem('engineering-atlas-shortlist-v1', JSON.stringify(shortlist)); }
  catch { notify('Browser storage is unavailable. Your shortlist will last for this page session.'); }
  $('shortlist-count').textContent = shortlist.length;
}

function toggleShortlist(id, checked) {
  if (checked && !shortlist.includes(id)) {
    if (shortlist.length >= 4) { notify('Compare up to four candidates at a time. Remove one from your shortlist first.'); return false; }
    shortlist.push(id);
  } else if (!checked) shortlist = shortlist.filter(item => item !== id);
  saveShortlist();
  return true;
}

function download(name, content, type = 'application/json') {
  const blob = new Blob([content], {type});
  const url = createObjectURL(blob);
  const a = element('a', {href: url, download: name});
  root.append(a); a.click(); a.remove();
  setTimeout(() => revokeObjectURL(url), 1500);
}

function populateSelect(id, rows) {
  const select = $(id);
  while (select.options.length > 1) select.remove(1);
  for (const row of rows) select.add(new Option(row.label, row.id));
}

function renderNavigation() {
  const counts = new Map(catalog.categories.map(c => [c.id, catalog.entries.filter(e => e.category === c.id).length]));
  $('all-count').textContent = catalog.entries.length;
  $('all-categories').classList.toggle('active', !state.category);
  $('all-categories').setAttribute('aria-pressed', String(!state.category));
  $('category-list').replaceChildren(...catalog.categories.map(category =>
    element('button', {type: 'button', class: 'nav-button' + (state.category === category.id ? ' active' : ''),
      'aria-pressed': String(state.category === category.id), onclick: () => setState({category: category.id})},
      element('span', {}, category.label), element('span', {class: 'nav-count'}, String(counts.get(category.id))))));
}

function renderStats() {
  const measured = catalog.entries.filter(e => evidenceFor(e, catalog) === 'measured').length;
  const recent = catalog.entries.filter(e => publicationYearMatches(e, '2026')).length;
  const sources = new Set(catalog.entries.flatMap(e => e.sources.map(source => source.url)));
  const stats = [[catalog.entries.length, 'Candidates'], [sources.size, 'Primary URLs'], [recent, '2026 publications'], [measured, 'Measured candidates']];
  $('stats').replaceChildren(...stats.map(([value, label]) => element('div', {}, element('dt', {}, label), element('dd', {}, String(value)))));
  $('snapshot').textContent = 'SNAPSHOT / ' + dateLabel(catalog.snapshot_date).toUpperCase();
  $('snapshot').title = catalog.snapshot_timezone + '; source check timestamps are UTC.';
}

function renderLayerGuide() {
  const layer = (catalog.layers || []).find(item => item.id === state.layer);
  const guide = $('layer-guide');
  guide.hidden = !layer;
  if (!layer) { guide.replaceChildren(); return; }
  const choices = [['Reference choices', 'baseline_ids'], ['Compare next', 'challenger_ids'], ['Research watchlist', 'watch_ids']];
  const groups = choices.map(([label, key]) => element('div', {}, element('h4', {}, label),
    layer[key].length ? element('ul', {}, layer[key].map(id => {
      const entry = catalog.entries.find(item => item.id === id);
      const view = encodeState({...parseState(''), layer: layer.id, q: entry.name});
      return element('li', {}, element('a', {href: '?' + view + '#catalog'}, entry.name));
    })) : element('p', {}, 'None selected for this role.')));
  guide.replaceChildren(element('p', {class: 'eyebrow'}, 'A STARTING POINT FOR THIS LAYER'),
    element('h3', {}, layer.label), element('p', {class: 'layer-decision'}, layer.decision),
    element('div', {class: 'layer-choices'}, groups),
    element('p', {class: 'layer-gate'}, element('strong', {}, 'Adoption gate: '), layer.gate),
    element('p', {class: 'layer-scope'}, 'Editorial roles, not measured winners. A layer can contain complementary components. Compare only the same functional role and workload; adding a component is a separate variable from replacing one.'));
  const plans = (catalog.test_plans || []).filter(plan => plan.layer_ids.includes(layer.id));
  if (plans.length) guide.append(element('div', {class: 'related-plans'}, element('h4', {}, 'Planned comparisons'),
    element('ul', {}, plans.map(plan => element('li', {}, planLink(plan))))));
}

function renderPlanGuide() {
  const plan = testPlanFor(catalog, state.plan);
  const guide = $('plan-guide');
  guide.hidden = !plan;
  $('plan-summary').textContent = (catalog.test_plans || []).length + ' planned comparisons. Plans describe work to run; they are not results.';
  if (!plan) { guide.replaceChildren(); return; }
  const groups = [['Reference contract', 'controls'], ['Required gates', 'gates'], ['Measure', 'metrics']];
  guide.replaceChildren(element('div', {class: 'plan-heading'},
      element('div', {}, element('p', {class: 'eyebrow'}, 'PLANNED / P' + plan.priority), element('h3', {}, plan.title)),
      element('button', {type: 'button', class: 'button primary', onclick: () => {
        download(plan.id + '.json', JSON.stringify(buildTestPlanProposal(catalog, plan.id), null, 2));
        notify('Plan download requested. Pin the baseline, workload and execution details before running.');
      }}, 'Export this plan ↓')),
    element('p', {class: 'plan-decision'}, plan.decision),
    element('p', {class: 'plan-scope'}, plan.candidate_ids.length + ' registered candidates · ' + plan.layer_ids.map(layerLabel).join(' · ') +
      '. Other filters can narrow the visible list; the plan export always includes every registered candidate.'),
    element('div', {class: 'plan-contract'}, groups.map(([label, key]) => element('div', {}, element('h4', {}, label), bulletList(plan[key])))),
    element('details', {class: 'plan-protocol'}, element('summary', {}, 'Execution protocol and evidence requirements'),
      bulletList(plan.protocol), element('p', {}, 'Baseline revisions, workload hashes, environment, acceptance thresholds and raw evidence remain unfilled until a real experiment is prepared. A shared plan can contain complementary components; compare only equivalent configurations.')));
}

function signal(entry) {
  if (state.sort === 'measured' || state.sort === 'external') {
    const m = measurement(entry, catalog, state), c = cohortFor(catalog, state);
    return [new Intl.NumberFormat('en', {maximumFractionDigits: c?.unit === 'ms' ? 4 : 2}).format(m.value) + ' ' + c.unit,
      c.direction === 'lower' ? 'Lower is better · this cohort' : 'Higher is better · this cohort'];
  }
  if (state.sort === 'community') {
    const score = communityScore(entry, catalog, state.track);
    if (!score) return ['Unrated', 'No reviewed reports'];
    return [score.eligible ? score.adjusted.toFixed(2) + ' / 5' : score.mean.toFixed(1) + ' / 5',
      score.count + ' reports · ' + (score.eligible ? 'adjusted mean' : 'not enough to rank')];
  }
  if (state.sort === 'recent') return [publishedDate(entry) ? dateLabel(publishedDate(entry)) : 'Undated', 'Latest cited publication'];
  if (state.sort === 'stars') {
    const s = repositorySignal(entry, catalog);
    return s ? ['☆ ' + compact(s.stars), 'GitHub · ' + dateLabel(s.observed_at)] : ['—', entry.repo ? 'Snapshot unavailable' : 'No GitHub repository'];
  }
  const labels = {1: 'Test first', 2: 'Test next', 3: 'Watch / explore'};
  return [labels[entry.priority], 'Editorial priority · P' + entry.priority];
}

function bulletList(items) { return element('ul', {}, items.map(item => element('li', {}, item))); }

function detail(entry) {
  const s = repositorySignal(entry, catalog);
  const sources = element('ul', {class: 'source-list'}, entry.sources.map(source => element('li', {},
    link(source.title, source.url), element('small', {},
      (source.published_at ? 'Published ' + dateLabel(source.published_at) + ' · ' : 'Publication date not recorded · ') +
      'Checked ' + dateLabel(source.checked_at) + ' UTC'), element('span', {}, source.note || ''))));
  const column1 = element('div', {}, element('h4', {}, 'What changed / why investigate'),
    element('p', {}, entry.latest_signal || entry.summary), element('h4', {}, 'Proposed test · ' + trackLabel(entry.evaluation.track)),
    element('p', {}, entry.evaluation.proposal), element('h4', {}, 'Measure'), bulletList(entry.evaluation.metrics),
    element('h4', {}, 'Constraints and possible disqualifiers'), bulletList(entry.evaluation.caveats));
  if (entry.layers?.length) column1.append(element('h4', {}, 'Stack layers'), element('p', {}, entry.layers.map(layerLabel).join(' · ')));
  const plans = plansForCandidate(entry, catalog);
  if (plans.length) column1.append(element('h4', {}, 'Registered test plans'),
    element('ul', {}, plans.map(plan => element('li', {}, planLink(plan)))));
  const column2 = element('div', {}, element('h4', {}, 'Primary sources'), sources,
    element('h4', {}, 'Test priority rationale'), element('p', {}, entry.priority_reason),
    element('h4', {}, 'Repository snapshot'), element('p', {}, s ?
      s.stars.toLocaleString() + ' stars · ' + s.forks.toLocaleString() + ' forks · ' +
      (s.license || 'License not identified by GitHub') + ' · ' + (s.archived ? 'Archived' : 'Not archived') +
      ' · observed ' + dateLabel(s.observed_at) + ' UTC. Popularity does not establish quality or license permission.' :
      'No repository snapshot is available. Missing data is not zero and does not imply poor quality.'));
  const observation = measurement(entry, catalog, state);
  if (observation) column1.append(element('h4', {}, 'Displayed measurement'),
    element('p', {}, observation.subject), evidenceLink('Inspect the recorded evidence ↗', observation),
    element('p', {}, observation.note || ''));
  const votes = communityScore(entry, catalog, entry.evaluation.track);
  if (votes) column2.append(element('h4', {}, 'Reviewed community reports'),
    element('p', {}, votes.count + ' reports; unadjusted mean ' + votes.mean.toFixed(2) + '/5. Moderation verifies submission structure, not the claim.'),
    element('ul', {}, votes.votes.map(v => element('li', {}, link('@' + v.author + ' · ' + v.score + '/5', v.issue_url)))));
  const actions = element('div', {class: 'entry-actions'}, link('Open project / paper ↗', entry.url, 'button secondary'),
    link('Submit experience rating ↗', ratingURL(entry), 'button secondary'));
  if (entry.repo) actions.append(link('GitHub repository ↗', 'https://github.com/' + entry.repo, 'button secondary'));
  return element('details', {class: 'card-detail'}, element('summary', {}, 'Sources, test proposal & constraints'),
    element('div', {class: 'detail-content'}, element('div', {class: 'detail-grid'}, column1, column2), actions));
}

function card(entry, index) {
  const isPaper = entry.kind === 'paper';
  const [value, label] = signal(entry);
  const measured = evidenceFor(entry, catalog) === 'measured';
  const publisherReported = publisherReportedFor(entry, catalog);
  const labelText = measured ? 'Atlas measured' : publisherReported ? 'Publisher reported' : 'Candidate';
  const check = element('input', {type: 'checkbox', 'aria-label': 'Shortlist ' + entry.name});
  check.checked = shortlist.includes(entry.id);
  check.addEventListener('change', () => { if (!toggleShortlist(entry.id, check.checked)) check.checked = false; });
  const icon = ['measured', 'external'].includes(state.sort) ? String(index + 1).padStart(2, '0') : isPaper ? 'P' : entry.kind === 'language' ? '{ }' : '↗';
  return element('article', {class: 'research-card', 'data-candidate': entry.id},
    element('div', {class: 'card-main'}, element('span', {class: 'entry-icon' + (isPaper ? ' paper' : ''), 'aria-hidden': 'true'}, icon),
      element('div', {}, element('div', {class: 'card-title'}, element('h3', {}, link(entry.name, entry.url)),
        element('span', {class: 'badge' + (measured ? ' measured' : '')}, labelText),
        entry.maturity === 'experimental' ? element('span', {class: 'badge experimental'}, 'Experimental') : null),
        element('p', {class: 'card-summary'}, entry.summary),
        element('div', {class: 'card-meta'}, element('span', {class: 'type'}, title(entry.kind)),
          element('span', {class: 'divider', 'aria-hidden': 'true'}, '/'), element('span', {}, categoryLabel(entry.category)),
          entry.tags.slice(0, 3).map(tag => element('span', {class: 'badge'}, tag)))),
      element('div', {class: 'card-side'}, element('span', {class: 'signal'}, value, element('small', {}, label)),
        element('label', {class: 'shortlist-label'}, check, 'Compare'))), detail(entry));
}

function renderRankingNote() {
  const c = cohortFor(catalog, state);
  const messages = {
    priority: 'Test priority is an editorial queue based on relevance, tractability and available evidence. It is not a performance ranking. Open each entry for its rationale.',
    name: 'Alphabetical catalog. Candidate status means source-reviewed and proposed for testing; it does not establish an engineering win.',
    recent: 'Sorted by the latest publication date in each entry’s cited sources. An old project can have a new release. Unknown publication dates sort last.',
    stars: 'GitHub stars measure attention, not quality or performance. These are dated snapshots; repositories without a snapshot sort last. A mirror can differ from the canonical project.',
    community: 'Community ranking is scoped to the selected track. At least ' + COMMUNITY_PRIOR.minimum + ' distinct reviewed accounts are needed to rank. Adjusted mean = (sum of ratings + 15) / (reports + 5). No votes are invented.',
    external: c ? c.description + ' ' + c.caveats.join(' ') + ' Positions describe only the candidates in this catalog, not the full source leaderboard.' : 'Select a benchmark version and protocol. Scores from different cohorts are never combined.',
    measured: c ? c.description + ' ' + c.caveats.join(' ') : 'Choose a local experiment cohort. A measured result is specific to its retained workload and environment.'
  };
  const content = element('p', {}, messages[state.sort]);
  if (c) content.append(' ', evidenceLink('Method and source ↗', c));
  if (state.sort === 'stars' && catalog.signals.errors.length) content.append(' Refresh history retains ' + catalog.signals.errors.length + ' retrieval errors, including resolved attempts; each successful snapshot keeps its actual observation date.');
  if (state.sort === 'community') {
    content.append(catalog.community.last_completed_at ? ' Last complete collection: ' + dateLabel(catalog.community.last_completed_at) + ' UTC.' : ' No complete community collection has been recorded.');
    if (catalog.community.errors.length) content.append(' Refresh history contains ' + catalog.community.errors.length + ' rejected reports or retrieval errors. A failed refresh retains the previous complete collection.');
    content.append(' ', link('Inspect the community snapshot ↗', REPO + '/blob/main/engineering/data/research-community.json'));
  }
  $('ranking-note').replaceChildren(element('span', {class: 'note-icon', 'aria-hidden': 'true'}, 'i'), content);
}

function render() {
  if (state.layer && !(catalog.layers || []).some(layer => layer.id === state.layer)) state.layer = '';
  renderNavigation();
  for (const key of ['layer', 'kind', 'maturity', 'evidence', 'year', 'track', 'plan', 'sort']) $(key).value = state[key];
  if ($('search').value !== state.q) $('search').value = state.q;
  renderReferenceGuides(state.q);
  const isBenchmark = ['external', 'measured'].includes(state.sort);
  $('cohort-control').hidden = !isBenchmark;
  populateSelect('cohort', catalog.results.cohorts.filter(c => c.evidence === (state.sort === 'measured' ? 'atlas_measured' : 'external_reported'))
    .map(c => ({id: c.id, label: c.label})));
  $('cohort').value = state.cohort;
  visibleQuery = queryCatalog(catalog, state);
  state.page = state.batch ? visibleQuery.page : 1;
  if(state.candidate && !visibleQuery.entries.some(e=>e.id===state.candidate)) state.candidate='';
  if(state.candidate && state.batch){state.page=Math.floor(visibleQuery.entries.findIndex(e=>e.id===state.candidate)/PAGE_SIZE)+1;visibleQuery=queryCatalog(catalog,state);}
  const query = encodeView(state);
  navigate?.('#research?'+(query||'q='),{replace:true});
  $('result-count').textContent = visibleQuery.total + ' of ' + catalog.entries.length + ' candidates' +
    (state.layer ? ' · ' + layerLabel(state.layer) : '') + (state.category ? ' · ' + categoryLabel(state.category) : '') +
    (testPlanFor(catalog, state.plan) ? ' · ' + testPlanFor(catalog, state.plan).title : '');
  if (!visibleQuery.total) $('results').replaceChildren(element('div', {class: 'empty'}, element('h3', {}, visibleQuery.reason ? 'Choose a comparison scope' : 'No matching candidates'),
    element('p', {}, visibleQuery.reason || 'Try fewer filters or a broader search. Missing results are not evidence that a project is unsuitable.')));
  else { const rows=state.batch?visibleQuery.visible:visibleQuery.entries; $('results').replaceChildren(...rows.map((entry,index)=>cachedCard(entry,(state.batch?(visibleQuery.page-1)*PAGE_SIZE:0)+index))); }
  renderDiscovery();
  if(state.candidate && state.candidate!==focusedCandidate){focusedCandidate=state.candidate;const target=cardCache.get(state.candidate);if(target?.isConnected){target.querySelector('details').open=true;target.classList.add('current-record');target.querySelector('summary').focus({preventScroll:true});target.scrollIntoView({block:'nearest'});}}
  if(!state.candidate)focusedCandidate='';
  $('previous').disabled = state.page <= 1; $('next').disabled = state.page >= visibleQuery.pages;
  $('previous').hidden = $('next').hidden = !state.batch; $('batch-mode').setAttribute('aria-pressed',String(state.batch));
  $('batch-mode').textContent=state.batch?'Show all results':'Browse 24 at a time';
  $('page-label').textContent = state.batch ? 'Page ' + state.page + ' of ' + visibleQuery.pages : 'All '+visibleQuery.total+' results shown';
  renderRankingNote();
  renderLayerGuide();
  renderPlanGuide();
}

function showComparison() {
  const entries = shortlist.map(id => catalog.entries.find(e => e.id === id)).filter(Boolean);
  const tracks = new Set(entries.map(e => e.evaluation.track));
  $('comparison-note').textContent = !entries.length ? 'Select Compare on up to four catalog entries to build a test plan.' :
    tracks.size > 1 ? 'These candidates belong to different tracks. Compare their fit and test proposals; their scores do not form a shared ranking.' :
    'Shared track: ' + trackLabel(entries[0].evaluation.track) + '. Validate workload, versions and output contracts before comparing performance.';
  $('comparison-cards').replaceChildren(...entries.map(entry => element('article', {class: 'comparison-card'},
    element('h3', {}, entry.name), element('p', {}, entry.summary), element('h4', {}, 'Track / stage'),
    element('p', {}, trackLabel(entry.evaluation.track) + ' · ' + title(entry.maturity)), element('h4', {}, 'Proposed experiment'),
    element('p', {}, entry.evaluation.proposal), element('h4', {}, 'Metrics'), bulletList(entry.evaluation.metrics),
    element('h4', {}, 'Disqualifying constraints'), bulletList(entry.evaluation.caveats), link('Primary source ↗', entry.url),
    element('br'), element('button', {type: 'button', class: 'button secondary', onclick: () => {
      toggleShortlist(entry.id, false); render(); showComparison();
    }}, 'Remove from shortlist'))));
  $('shortlist-export').disabled = !entries.length;
  if (!$('compare-dialog').open) $('compare-dialog').showModal();
}

function bindEvents() {
  $('search').parentElement.hidden=false;
  $('batch-mode').addEventListener('click',()=>setState({batch:!state.batch,page:1,candidate:''},false));
  $('wave-drop').addEventListener('click',()=>{waveOffset+=6;renderDiscovery();});
  $('pulse-toggle').addEventListener('click',()=>{const panel=$('pulse-fields');panel.hidden=!panel.hidden;$('pulse-toggle').setAttribute('aria-expanded',String(!panel.hidden));if(!panel.hidden)renderDiscovery();});
  root.addEventListener('keydown',e=>{if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();$('search').focus();}},{signal:lifetime.signal});
  $('search').addEventListener('input', e => setState({q: e.target.value}));
  for (const key of ['layer', 'kind', 'maturity', 'evidence', 'year', 'track', 'plan', 'cohort']) $(key).addEventListener('change', e => setState({[key]: e.target.value}));
  $('sort').addEventListener('change', e => {
    const sort = e.target.value;
    const type = sort === 'measured' ? 'atlas_measured' : sort === 'external' ? 'external_reported' : null;
    setState({sort, cohort: type ? catalog.results.cohorts.find(c => c.evidence === type)?.id || '' : '',
      ...(type ? {q: '', category: '', layer: '', plan: '', kind: '', maturity: '', evidence: '', year: '', track: ''} : {})});
  });
  $('all-categories').addEventListener('click', () => setState({category: ''}));
  $('reset').addEventListener('click', () => { state = parseView(''); render(); });
  for (const [id, change] of [['previous', -1], ['next', 1]]) $(id).addEventListener('click', () => { setState({page: state.page + change}, false); $('catalog').scrollIntoView({block: 'start'}); });
  $('export').addEventListener('click', () => download('athena-research-catalog.csv', exportCSV(visibleQuery.entries, catalog, state), 'text/csv;charset=utf-8'));
  $('share').addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(shareURL()); notify('Link copied. Search, filters and sort order are included.'); }
    catch { notify('Copy the address bar URL to share this exact view.'); }
  });
  $('compare-open').addEventListener('click', showComparison);
  $('compare-close').addEventListener('click', () => $('compare-dialog').close());
  $('shortlist-clear').addEventListener('click', () => { shortlist = []; saveShortlist(); render(); showComparison(); });
  $('shortlist-export').addEventListener('click', () => {
    const entries = shortlist.map(id => catalog.entries.find(e => e.id === id)).filter(Boolean);
    download('athena-research-test-plan.json', JSON.stringify({schema_version: 1, evidence: 'proposal_not_run',
      exported_at: new Date().toISOString(), catalog_snapshot: catalog.snapshot_date,
      required_before_execution: ['Exact baseline and candidate revisions', 'Workload and expected complete-output hashes',
        'Hardware, OS and toolchain', 'Quality, security and resource gates', 'Trial order and retained raw evidence'],
      selected_layer: state.layer || null,
      selected_plan: state.plan || null,
      registered_plans: [...new Set(entries.flatMap(entry => plansForCandidate(entry, catalog).map(plan => plan.id)))],
      candidates: entries.map(e => ({id: e.id, name: e.name, url: e.url, layers: e.layers || [], evaluation: e.evaluation, source_ids: e.source_ids}))}, null, 2));
  });
  // The Athena shell owns history and route changes.
}

async function main() {
  try {
    const response = await fetch(new URL('./catalog.json',import.meta.url),{signal:lifetime.signal});
    if (!response.ok) throw new Error('Catalog request returned HTTP ' + response.status);
    catalog = await response.json(); if(disposed)return;
    if (catalog.schema_version !== 1 || !Array.isArray(catalog.entries)) throw new Error('Unsupported catalog format');
    prepareCatalog(catalog);
    for (const key of ['category', 'track']) if (state[key] && !catalog[key === 'category' ? 'categories' : 'tracks'].some(x => x.id === state[key])) state[key] = '';
    populateSelect('kind', [...new Set(catalog.entries.map(e => e.kind))].sort().map(id => ({id, label: title(id)})));
    populateSelect('track', catalog.tracks);
    populateSelect('layer', catalog.layers || []);
    populateSelect('plan', [...(catalog.test_plans || [])].sort((a, b) => a.priority - b.priority || a.title.localeCompare(b.title))
      .map(plan => ({id: plan.id, label: 'P' + plan.priority + ' · ' + plan.title})));
    try { const saved = initialState?.shortlist || JSON.parse(localStorage.getItem('engineering-atlas-shortlist-v1') || '[]');
      if (Array.isArray(saved)) shortlist = [...new Set(saved)].filter(id => catalog.entries.some(e => e.id === id)).slice(0, 4);
    } catch { shortlist = []; }
    $('shortlist-count').textContent = shortlist.length;
    renderStats(); bindEvents(); render(); loaded=true;
  } catch (error) {
    if(disposed)return;
    $('result-count').textContent = 'Catalog could not be loaded.';
    $('results').replaceChildren(element('div', {class: 'empty'}, element('h3', {}, 'The catalog is temporarily unavailable'),
      element('p', {}, error.message + '. Reload the page or browse the Markdown catalog.'),
      link('Open the complete catalog ↗', REPO + '/blob/main/engineering/docs/research-catalog.md', 'button secondary')));
  }
}
await main();

  return {unmount,setTheme,ready:loaded,setRoute(value){if(disposed||!catalog)return;const next=parseView(value.includes('?')?value.slice(value.indexOf('?')+1):'');if(encodeView(next)!==encodeView(state)){state=next;render();}},setSearch(q){if(disposed||!catalog)return;setState({q:String(q??'').slice(0,300)});},exportState(){return {query:encodeView(state),shortlist:[...shortlist],loaded};}};
}
