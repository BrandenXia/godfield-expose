const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const crypto=require('node:crypto');
const {normalizeRoom}=require('../extension/snapshot.js');
const {prepare}=require('../extension/advisor.js');
const payload=require('../extension/bot-engine.js');
const context=vm.createContext({});
vm.runInContext(fs.readFileSync('extension/catalog.js','utf8')+';globalThis.catalog=GODFIELD_CATALOG;',context);
const catalog=context.catalog;
const binary=Buffer.from(payload.base64,'base64');
const initialized=WebAssembly.instantiate(binary,{}).then(({instance})=>{
  const w=instance.exports;
  function call(value){
    const bytes=Buffer.from(JSON.stringify(value)),ptr=w.alloc(bytes.length);
    try{new Uint8Array(w.memory.buffer,ptr,bytes.length).set(bytes);const len=w.run(ptr,bytes.length);return JSON.parse(Buffer.from(w.memory.buffer,w.output_ptr(),len).toString());}
    finally{w.dealloc(ptr,bytes.length);}
  }
  assert.deepEqual(call({op:'init',catalog:catalog.models}),{ready:true});return call;
});
const player=(id,models,extras={})=>({id,name:`Player ${id}`,hp:40,mp:10,cp:20,team:0,
  items:models.map((modelId,i)=>({id:i+1,modelId})),...extras});
const room=(players,extras={})=>({game:{players,gf:5,attackTurnPlayerId:1,attacks:[],updateCount:10,...extras}});
async function analyze(raw){const state=normalizeRoom(raw),call=await initialized;return call({state});}

test('bundled bot is a verified WebAssembly module with no host imports',()=>{
  assert.equal(crypto.createHash('sha256').update(binary).digest('hex'),payload.sha256);
  assert.deepEqual(WebAssembly.Module.imports(new WebAssembly.Module(binary)),[]);
});
test('solo duels with missing or null teams still recommend attacks and defenses',async()=>{
  const raw=room([player(1,[57,145]),player(2,[180],{hp:5,team:null})]);
  delete raw.game.players[0].team;
  const state=normalizeRoom(raw);
  assert.deepEqual(state.players.map(p=>p.team),[0,0]);
  assert.equal(prepare(state).error,undefined);
  const turn=await analyze(raw);
  assert.equal(turn.error,undefined);assert.equal(turn.actorId,1);assert.equal(turn.phase,'turn');
  raw.game.attacks=[{playerId:1,targetPlayerId:2,itemModelIds:[57],atk:30}];
  const defense=await analyze(raw);
  assert.equal(defense.error,undefined);assert.equal(defense.actorId,2);
  assert.deepEqual(defense.command,{itemIds:[1]});
  raw.game.players[0].team=99;
  assert.match((await analyze(raw)).error,/team/);
});
test('full-information search recommends a winning attack and preserves real Dream cards',async()=>{
  const raw=room([player(1,[57,145],{curses:['dream']}),player(2,[59],{hp:5})]);
  raw.game.players[0].items[0].fakeModelId=3;
  const before=JSON.stringify(raw),result=await analyze(raw);
  assert.equal(result.information,'full');assert.equal(result.phase,'turn');
  assert.deepEqual(result.command,{itemIds:[1],targetPlayerId:2});
  assert.equal(result.candidates[result.chosen].value,1);
  assert.deepEqual(result.hands.map(p=>p.models),[[57,145],[59]]);
  assert.equal(JSON.stringify(raw),before);
});
test('opponents actual unperformed hands change rollout values, rather than being re-sampled',async()=>{
  const open=await analyze(room([player(1,[57,59]),player(2,[59],{hp:5})]));
  const guarded=await analyze(room([player(1,[57,59]),player(2,[190],{hp:5})]));
  const score=result=>result.candidates.find(c=>JSON.stringify(c.command)===JSON.stringify({itemIds:[1],targetPlayerId:2})).value;
  assert.equal(score(open),1);assert.ok(score(guarded)<score(open));
  assert.deepEqual(guarded.hands[1].models,[190]);
});
test('retrained checkpoints match their recorded training artifacts',()=>{
  const report=require('../docs/benchmarks/advisor-0.9.0-training.json');
  for(const mode of ['duel','multi']){
    const bytes=fs.readFileSync(`bot-engine/models/fullinfo-${mode}.json`);
    assert.equal(crypto.createHash('sha256').update(bytes).digest('hex'),report[mode].trainedSha256);
    assert.notEqual(report[mode].trainedSha256,report[mode].initialSha256);
  }
});
test('retrained advice selects the matching model and policy, with real opponent cards',async()=>{
  const call=await initialized;
  const state=normalizeRoom(room([player(1,[57,59]),player(2,[145,190,59])]));
  const original=call({state}),trained=call({state:{...state,advisorModel:'fullinfo'}});
  assert.equal(trained.error,undefined);assert.equal(trained.model,'fullinfo');assert.equal(trained.policy,'duel');
  assert.deepEqual(trained.hands,original.hands);
  assert.deepEqual(original,call({state:{...state,advisorModel:'original'}}));
  assert.ok(trained.candidates.some(c=>original.candidates.some(o=>
    JSON.stringify(c.command)===JSON.stringify(o.command)&&Math.abs(c.value-o.value)>1e-8)));
  const open=call({state:{...normalizeRoom(room([player(1,[57,59]),player(2,[59],{hp:5})])),advisorModel:'fullinfo'}});
  const guarded=call({state:{...normalizeRoom(room([player(1,[57,59]),player(2,[190],{hp:5})])),advisorModel:'fullinfo'}});
  const score=r=>r.candidates.find(c=>JSON.stringify(c.command)===JSON.stringify({itemIds:[1],targetPlayerId:2})).value;
  assert.equal(score(open),1);assert.ok(score(guarded)<score(open));
  for(const teams of [false,true]){
    const players=[1,2,3,4].map(id=>player(id,[59,145],{team:teams?1+(id%2):0}));
    const result=call({state:{...normalizeRoom(room(players)),advisorModel:'fullinfo'}});
    assert.equal(result.error,undefined);assert.equal(result.policy,teams?'team':'ffa');
    assert.equal(result.model,'fullinfo');assert.equal(result.candidates.filter(c=>c.recommended).length,1);
  }
});
test('learned policies rerank the shortlist and keep the original seat count after eliminations',async()=>{
  const call=await initialized;
  const fixture=require('./fixtures/advisor-revealed-hands.json')[2];
  const duel=call({state:fixture.state});
  assert.equal(duel.policy,'duel-wide');
  assert.ok(duel.candidates.some(c=>c.heuristic>duel.candidates[0].heuristic));
  const multi=await analyze(room([player(1,[57,145]),player(2,[59]),player(3,[],{hp:0,dead:true})]));
  assert.equal(multi.policy,'multi-wide2');
  assert.ok(multi.candidates.length>1&&multi.candidates.every(c=>c.source==='learned'));
});
test('revealed-hand screening preserves the learned shortlist and refuses marginal extra moves',async()=>{
  const call=await initialized;
  let marginal=false;
  for(const fixture of require('./fixtures/advisor-revealed-hands.json')){
    const before=JSON.stringify(fixture.state),baseline=call({state:fixture.state});
    assert.equal(baseline.expandedSearch,false);assert.equal(baseline.screened,0);
    const result=call({state:{...fixture.state,expandedSearch:true}});
    assert.equal(result.error,undefined);
    assert.ok(result.screened>result.baselineCandidates);
    assert.equal(result.screeningWorlds,4);
    assert.ok(result.candidates.length<=result.baselineCandidates+6);
    assert.deepEqual(result.candidates.slice(0,result.baselineCandidates).map(c=>c.command),baseline.candidates.map(c=>c.command));
    assert.equal(result.extraMargin,0.05);
    assert.ok(result.candidates.some(c=>c.source==='revealed-hands'));
    assert.equal(result.candidates[result.chosen].source,'learned');
    const gain=Math.max(...result.candidates.slice(result.baselineCandidates).map(c=>c.value))-baseline.candidates[baseline.chosen].value;
    if(gain>0&&gain<=result.extraMargin)marginal=true;
    assert.deepEqual(result.command,baseline.command);
    assert.equal(JSON.stringify(fixture.state),before);
  }
  assert.ok(marginal,'at least one extra move scores slightly above the standard recommendation');
});
test('guarded screening accepts an extra move only with sufficient estimated improvement',async()=>{
  const call=await initialized;
  const [first,promoted,last]=require('./fixtures/advisor-guarded-moves.json');
  // This formerly omitted move now makes the default shortlist.
  const learned=call({state:promoted.state});
  assert.ok(learned.candidates.some(c=>c.source==='learned'&&JSON.stringify(c.command)===JSON.stringify(promoted.command)));
  for(const fixture of [first,last]){
    const baseline=call({state:fixture.state});
    const result=call({state:{...fixture.state,expandedSearch:true}});
    assert.equal(result.error,undefined);
    assert.equal(result.candidates[result.chosen].source,'revealed-hands');
    assert.deepEqual(result.command,fixture.command);
    assert.deepEqual(result.candidates.slice(0,result.baselineCandidates).map(c=>c.command),baseline.candidates.map(c=>c.command));
    assert.ok(result.candidates[result.chosen].value-baseline.candidates[baseline.chosen].value>result.extraMargin);
  }
});
test('defense belongs to the pending target and blocks a lethal attack',async()=>{
  const result=await analyze(room([player(1,[59]),player(2,[180],{hp:5})],{
    attacks:[{playerId:1,targetPlayerId:2,itemModelIds:[57],atk:30}]
  }));
  assert.equal(result.actorId,2);assert.equal(result.phase,'defense');
  assert.deepEqual(result.command,{itemIds:[1]});
});
test('a guardian attack resumes the actual turn without applying disease twice',async()=>{
  const raw=room([player(1,[180,57],{hp:1,curses:['cold']}),player(2,[145],{hp:5})],{
    attacks:[{playerId:2,targetPlayerId:1,itemModelIds:[6]}]
  });
  const ordinary=await analyze(raw);
  raw.game.events=[{action:'attackByGuardian',userId:'private'}];
  const guarded=await analyze(raw);
  const defense=r=>r.candidates.find(c=>c.kind==='defend').value;
  assert.equal(guarded.actorId,1);
  assert.equal(defense(ordinary),0);
  assert.ok(defense(guarded)>0);
  assert.ok(!JSON.stringify(prepare(normalizeRoom(raw))).includes('private'));
});
test('purchase belongs to the buyer, and an unaffordable purchase is declined',async()=>{
  const call=await initialized;
  const state=normalizeRoom(room([player(1,[59],{cp:0}),player(2,[145])],{
    attacks:[{playerId:1,targetPlayerId:2,itemModelIds:[5],buyingItemModelId:57}]
  }));
  for(const expandedSearch of [true,false]){
    const result=call({state:{...state,expandedSearch}});
    assert.equal(result.actorId,1);assert.equal(result.phase,'buy');
    assert.deepEqual(result.candidates.map(c=>c.command),[{bought:false}]);
    assert.deepEqual(result.command,{bought:false});
  }
  state.players[0].cp=99;
  assert.deepEqual(call({state}).candidates.map(c=>c.command.bought).sort(),[false,true]);
});
test('a dead player’s final attack still receives a defense recommendation',async()=>{
  const result=await analyze(room([player(1,[],{dead:true,hp:0}),player(2,[190],{hp:5,confusionCount:2})],{
    attacks:[{playerId:1,targetPlayerId:2,itemModelIds:[112],atk:30}]
  }));
  assert.equal(result.error,undefined);assert.equal(result.phase,'defense');assert.equal(result.actorId,2);
  assert.deepEqual(result.command,{itemIds:[1]});
});
test('search preserves a defense for the lethal second attack and retains later hit probabilities',async()=>{
  const raw=room([player(1,[59],{hp:5}),player(2,[190],{hp:5})],{
    attacks:[{playerId:1,targetPlayerId:2,itemModelIds:[59]},
      {playerId:1,targetPlayerId:2,itemModelIds:[57],atk:30,hitRate:100}]
  });
  const guaranteed=await analyze(raw);
  assert.deepEqual(guaranteed.command,{}); // Save Super Mirror for the second hit.
  const reflect=result=>result.candidates.find(c=>c.command.itemIds?.[0]===1).value;
  assert.equal(reflect(guaranteed),0);
  raw.game.attacks[1].hitRate=1;
  const rare=await analyze(raw);
  assert.ok(reflect(rare)>reflect(guaranteed));
});
test('teams, eliminated seats, pending refills and performed miracles survive the engine adapter',async()=>{
  const raw=room([player(1,[57],{team:1}),player(2,[145],{team:1}),player(3,[59],{hp:5,team:2}),player(4,[],{dead:true,hp:0})]);
  raw.game.players[1].items.push({id:0,modelId:0},{id:2,modelId:211,used:true});
  const result=await analyze(raw);
  assert.equal(result.error,undefined);assert.equal(result.hands.length,4);
  assert.equal(result.hands[1].debt,1);assert.deepEqual(result.hands[1].models,[145,211]);
  assert.ok(result.candidates.filter(c=>c.kind==='weapon').every(c=>c.command.targetPlayerId===3));
});
test('partial, oversized, stale, cached and invalid positions do not produce confident moves',async()=>{
  const raw=room([player(1,[57]),player(2,[59])]);
  let state=normalizeRoom(raw);
  assert.match(prepare({...state,fromCache:true}).error,/confirmed/);
  assert.match(prepare({...state,pendingWrites:true}).error,/confirmed/);
  assert.match(prepare({...state,status:'finished'}).error,/finished/);
  assert.ok(prepare({...state,decision:{...state.decision,complete:false}}).error);
  delete raw.game.players[1].items;
  state=normalizeRoom(raw);assert.match(prepare(state).error,/inventories/);
  const call=await initialized;assert.match(call({state}).error,/inventories/);
  raw.game.players[1].items=[{id:1,modelId:0}];assert.match((await analyze(raw)).error,/concealed/);
  raw.game.players[1].items=[{id:1,modelId:59},{id:1,modelId:57}];assert.match((await analyze(raw)).error,/Duplicate item/);
  raw.game.players[1].items=Array.from({length:65},(_,i)=>({id:i+1,modelId:59}));assert.ok(prepare(normalizeRoom(raw)).error);
  raw.game.players[1].items=[{id:1,modelId:999999}];assert.ok((await analyze(raw)).error);
});
test('decision input retains queue and public metadata but omits account data',()=>{
  const raw=room([player(1,[57],{guardian:'mars',confusionCount:2,userId:'private-account'}),player(2,[59])],{
    attacks:[{playerId:2,targetPlayerId:1,itemModelIds:[59],reversed:true,userId:'private-account'},
      {playerId:2,targetPlayerId:1,itemModelIds:[57],atk:12,hitRate:75,mp:8,cp:3}],tiebreakGF:100
  });
  const state=normalizeRoom(raw);
  assert.equal(state.decision.attacks.length,2);assert.equal(state.decision.attacks[1].atk,12);
  assert.equal(state.players[0].guardian,'mars');assert.equal(state.players[0].confusionCount,2);
  assert.ok(!prepare(state).error);assert.ok(!JSON.stringify(state).includes('private-account'));
  const prepared=prepare(normalizeRoom(raw));assert.equal(prepared.actorId,1);assert.equal(prepared.phase,'defense');
  assert.ok(!JSON.stringify(prepared.position).includes('private-account'));
  raw.game.attacks=[];assert.match(prepare(normalizeRoom(raw)).error,/Confusion/);
});

test('worker scheduling drops superseded results, coalesces pending updates and clears on exit',async()=>{
  const workers=[],messages=[];
  class Worker {
    constructor(){this.sent=[];workers.push(this);}
    postMessage(message){this.sent.push(message);}
    terminate(){this.terminated=true;}
    receive(data){this.onmessage?.({data});}
  }
  const c=vm.createContext({module:{exports:{}},Worker,Blob,Uint8Array,atob,queueMicrotask,setTimeout,clearTimeout,
    URL:{createObjectURL:()=> 'blob:fixture',revokeObjectURL:()=>{}},GODFIELD_BOT_ENGINE:{base64:'AA=='},
    GODFIELD_CATALOG:{models:[],languages:{en:{names:[]}}}});
  vm.runInContext(fs.readFileSync('extension/advisor.js','utf8'),c);
  const engine=c.module.exports.createEngine((...args)=>messages.push(args));
  const first=engine.analyze({updateCount:1});await Promise.resolve();const worker=workers[0];
  worker.receive({type:'ready'});
  engine.analyze({updateCount:2});const latest=engine.analyze({updateCount:3});await Promise.resolve();
  worker.receive({type:'result',id:first,result:{command:{}},elapsed:1});
  assert.equal(messages.length,0);
  assert.deepEqual(worker.sent.filter(m=>m.type==='analyze').map(m=>m.state.updateCount),[1,3]);
  worker.receive({type:'result',id:latest,result:{command:{itemIds:[1]}},elapsed:1});
  assert.equal(messages.length,1);assert.equal(messages[0][0],latest);
  engine.analyze({updateCount:4});engine.clear();await Promise.resolve();
  assert.equal(worker.terminated,true);assert.equal(worker.onmessage,null);
});
