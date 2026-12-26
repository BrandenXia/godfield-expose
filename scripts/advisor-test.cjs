const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const path=require('node:path');
const fs=require('node:fs/promises');
const os=require('node:os');
async function run(mode){
  const profile=await fs.mkdtemp(path.join(os.tmpdir(),'godfield-advisor-'));
  const userscript=mode==='userscript';let context;
  try{
    const extension=path.resolve(__dirname,'../extension');
    context=await chromium.launchPersistentContext(profile,{channel:'chromium',headless:true,
      args:userscript?['--disable-extensions']:[`--disable-extensions-except=${extension}`,`--load-extension=${extension}`],viewport:{width:1280,height:900}});
    if(userscript)await context.addInitScript({path:path.resolve(__dirname,'../userscript/godfield-room-inspector.user.js')});
    const page=await context.newPage(),errors=[],requests=[];
    page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>requests.push(r.url()));
    const consoleErrors=[];page.on('console',m=>{if(m.type()==='error')consoleErrors.push(m.text());});
    await page.route('https://godfield.net/**',async route=>{
      const url=new URL(route.request().url());
      if(url.pathname.startsWith('/images/')){
        const file=path.basename(url.pathname);
        if(['ice-armor.webp','torch.webp','god-shield.webp','super-mirror.webp'].includes(file))return route.fulfill({contentType:'image/webp',body:await fs.readFile(path.join(__dirname,'../tests/assets',file))});
        return route.fulfill({status:404,body:''});
      }
      return route.fulfill({contentType:'text/html',body:`<!doctype html><html><head><meta charset="utf-8"></head><body style="background:#55bb99;font-family:system-ui">
        <h1 style="margin-left:400px">Local bot advisor fixture</h1><button id="play" style="margin-left:450px">Game action</button>
        <div id="main" style="margin:30px 0 0 450px"></div>
        <script>
        window.clicks=0;window.subscriptions=0;window.deliver=null;window.lastSnapshot=null;
        document.getElementById('play').onclick=()=>clicks++;
        window.firebase={onSnapshot(ref,next){subscriptions++;deliver=next;return()=>{};}};
        window.leave=firebase.onSnapshot({path:'modes/duel/rooms/advisor'},s=>lastSnapshot=s);
        window.room={game:{gf:10,updateCount:10,updatedAt:{seconds:100,nanoseconds:0},attackTurnPlayerId:1,attacks:[],tiebreakGF:100,players:[
          {id:1,name:'You',hp:40,mp:10,cp:20,curses:['dream','fog'],items:[{id:1,modelId:57,fakeModelId:3},{id:2,modelId:145}]},
          {id:2,name:'Opponent',hp:5,mp:10,cp:20,team:null,items:[{id:1,modelId:59}],userId:'private-account'}]}};
        window.paintNative=()=>{
          const main=document.querySelector('#main');main.replaceChildren();
          const register=(view)=>{
            const click=()=>clicks++;
            click.___dart__$dart_dartClosure_dartJSInterop_fixture={a:{a:view}};
            view.a.addEventListener('click',click);main.append(view.a);
          };
          for(const p of room.game.players){
            const a=document.createElement('div');a.id='native-player-'+p.id;a.textContent=p.name;
            Object.assign(a.style,{width:'390px',height:'40px',position:'relative',background:'#eeffee',margin:'8px'});
            const plate=document.createElement('span');a.append(plate);
            register({a,c:p.id,e:p.name,Q:{a:plate}});
            for(const item of p.items){
              const a=document.createElement('div');a.id='native-card-'+p.id+'-'+item.id;a.textContent='Card '+item.id+' / model '+item.modelId;
              Object.assign(a.style,{width:'80px',height:'100px',position:'relative',background:'#eeffee',margin:'8px',display:'inline-block'});
              register({a,c:item.id,e:{a:item.modelId},f:item.fakeModelId?{a:item.fakeModelId}:null});
            }
          }
        };paintNative();
        window.emit=(metadata={})=>deliver({data:()=>room,metadata});emit();
        </script></body></html>`});
    });
    await page.goto('https://godfield.net/?lang=en');
    const advisor=page.locator('#godfield-move-advisor');
    const inspector=page.locator('#godfield-room-inspector');
    await page.locator('#native-card-1-1[data-gfi-advisor-label="1 · Best"]').waitFor();
    assert.equal(await advisor.isVisible(),false);
    assert.equal(await advisor.evaluate(n=>n.getRootNode().host.id),'godfield-room-inspector');
    await inspector.getByRole('button',{name:'Expand inspector',exact:true}).click();
    await inspector.getByRole('button',{name:'Move advisor',exact:true}).click();
    await advisor.locator('.best').filter({hasText:'Best move: God Sword'}).waitFor({timeout:15000}).catch(async error=>{
      console.error({mode,advisor:await advisor.locator('.best').textContent({timeout:1000}).catch(()=>null),errors,consoleErrors});throw error;
    });
    await advisor.getByText('Target: Opponent (player 2)',{exact:true}).first().waitFor();
    const marks=page.locator('#main [data-gfi-advisor-highlight]');
    await page.locator('#native-card-1-1[data-gfi-advisor-label="1 · Best"]').waitFor();
    await page.locator('#native-player-2[data-gfi-advisor-highlight="target"]').waitFor();
    assert.equal(await marks.count(),2);
    assert.equal(await advisor.locator('.best.recommended').count(),1);
    await page.locator('#native-card-1-1').click();assert.equal(await page.evaluate(()=>clicks),1);
    // Recreated native views receive fresh highlights without another snapshot.
    await page.evaluate(()=>paintNative());
    await page.locator('#native-card-1-1[data-gfi-advisor-label="1 · Best"]').waitFor();
    assert.match(await advisor.locator('.notice').innerText(),/Fog is active/);
    await page.getByRole('button',{name:'Game action',exact:true}).click();assert.equal(await page.evaluate(()=>clicks),2);
    assert.equal(await page.evaluate(()=>subscriptions),1);
    assert.equal(await page.evaluate(()=>lastSnapshot.data()===room&&room.game.players[0].items[0].fakeModelId===3),true);
    await advisor.getByText('Alternatives & full information',{exact:true}).click();
    assert.ok(await advisor.locator('.candidates li').count()>1);
    await advisor.locator('.candidates .scores').filter({hasText:'Learned shortlist'}).first().waitFor();
    await advisor.locator('.player summary').filter({hasText:'Opponent'}).click();
    await advisor.locator('.player').filter({hasText:'Opponent'}).getByRole('group',{name:'Torch',exact:true}).waitFor();
    assert.ok(!(await advisor.innerText()).includes('private-account'));
    // Locale changes use the same analyzed move, rendered in the new language.
    await inspector.getByLabel('Item language').selectOption('ja');
    await advisor.locator('.best').filter({hasText:'神の剣'}).waitFor();
    await inspector.getByLabel('Item language').selectOption('en');
    await inspector.getByRole('button',{name:'Collapse inspector',exact:true}).click();
    assert.equal(await advisor.isVisible(),false);
    assert.equal(await marks.count(),2);
    await inspector.getByRole('button',{name:'Expand inspector',exact:true}).click();
    await inspector.getByRole('button',{name:'Name labels',exact:true}).click();
    assert.equal(await advisor.isVisible(),false);
    await inspector.getByRole('button',{name:'Move advisor',exact:true}).click();
    assert.equal(await inspector.getByLabel('Rule text').isVisible(),false);
    await inspector.getByRole('button',{name:'Back to items',exact:true}).click();
    assert.equal(await advisor.isVisible(),false);
    await inspector.getByRole('button',{name:'Move advisor',exact:true}).click();
    // Rapid updates must never leave an older actor/phase recommendation on screen.
    await page.evaluate(()=>{room.game.updateCount++;emit();room.game.updateCount++;room.game.players[1].items=[{id:1,modelId:180}];room.game.attacks=[{playerId:1,targetPlayerId:2,itemModelIds:[57],atk:30}];paintNative();emit();});
    await advisor.locator('.status').filter({hasText:'Opponent · Defense · update 12'}).waitFor();
    await advisor.locator('.best').filter({hasText:'Best move: God Shield'}).waitFor();
    await page.locator('#native-card-2-1[data-gfi-advisor-label="1 · Best"]').waitFor();
    assert.equal(await marks.count(),1);
    await page.evaluate(()=>{room.game.updateCount++;room.game.players[0].cp=0;room.game.attacks=[{playerId:1,targetPlayerId:2,itemModelIds:[5],buyingItemModelId:57}];emit();});
    await advisor.locator('.best').filter({hasText:'Best move: Decline God Sword'}).waitFor();
    assert.equal(await marks.count(),0);
    // Cached state clears the result, and confirmed state recomputes it.
    await page.evaluate(()=>emit({fromCache:true}));await advisor.locator('.best').filter({hasText:'confirmed live snapshot'}).waitFor();
    assert.equal(await advisor.locator('.candidates li').count(),0);
    assert.equal(await marks.count(),0);
    await page.evaluate(()=>emit());await advisor.locator('.best').filter({hasText:'Best move: Decline God Sword'}).waitFor();
    await page.evaluate(()=>{room.game.updateCount=11;emit();});await advisor.locator('.best').filter({hasText:'older snapshot'}).waitFor();
    await page.evaluate(()=>{room.game.updateCount=1;room.game.events=[{action:'startGame'}];emit();});
    await advisor.locator('.best').filter({hasText:'older snapshot'}).waitFor();
    await page.evaluate(()=>{room.game.updateCount=1000;emit({fromCache:true});});
    await advisor.locator('.best').filter({hasText:'confirmed live snapshot'}).waitFor();
    await page.evaluate(()=>{room.game.updateCount=14;room.game.attacks=[];room.game.players[0].items[0].modelId=0;emit();});
    await advisor.locator('.best').filter({hasText:'concealed'}).waitFor();
    await page.evaluate(()=>{room.game.updateCount++;room.game.players[0].items[0].modelId=57;emit();});
    await advisor.locator('.best').filter({hasText:'Best move:'}).waitFor();
    // Identical IDs/models in multiple hands have no reliable native owner.
    // Keep the panel recommendation, but never guess which native card to mark.
    await page.evaluate(()=>{room.game.updateCount++;room.game.players[1].items.push({id:1,modelId:57});room.game.players[1].items[0].id=3;paintNative();emit();});
    await advisor.locator('.best').filter({hasText:'Best move:'}).waitFor();
    assert.equal(await page.locator('#main [data-gfi-advisor-highlight="card"]').count(),0);
    // The docked view explains incomplete data and clears native highlights.
    await page.evaluate(()=>{delete room.game.gf;emit();});
    await advisor.locator('.best').filter({hasText:'complete turn information'}).waitFor();
    assert.equal(await marks.count(),0);
    await page.evaluate(()=>{room.game.gf=10;room.game.players[1].items=[{id:1,modelId:180}];paintNative();emit();});
    await advisor.locator('.best').filter({hasText:'Best move:'}).waitFor();
    // A genuinely new game may restart at version one with a newer timestamp.
    await page.evaluate(()=>{room.game.updateCount=1;room.game.updatedAt.seconds=200;emit();});
    await advisor.locator('.status').filter({hasText:'update 1'}).waitFor();
    await advisor.locator('.best').filter({hasText:'Best move:'}).waitFor();
    // The advisor is scrollable and can be collapsed on a narrow screen.
    await page.setViewportSize({width:390,height:700});
    await advisor.getByRole('button',{name:'Collapse move advisor',exact:true}).click();
    assert.equal(await advisor.locator('.content').isVisible(),false);
    await advisor.getByRole('button',{name:'Expand move advisor',exact:true}).click();
    const box=await advisor.boundingBox();assert.ok(box.x>=0&&box.x+box.width<=390);
    const mobile=await inspector.locator('.panel').boundingBox();assert.ok(mobile.y>=0&&mobile.y+mobile.height<=700);
    await fs.mkdir('test-results',{recursive:true});await page.screenshot({path:`test-results/advisor-mobile-${mode}.png`});
    await page.setViewportSize({width:844,height:390});
    const landscape=await inspector.locator('.panel').boundingBox();assert.ok(landscape.y>=0&&landscape.y+landscape.height<=390,JSON.stringify(landscape));
    await page.setViewportSize({width:1280,height:900});await page.screenshot({path:`test-results/advisor-${mode}.png`});
    // A lethal attack requires both armor cards; badges follow command order,
    // even if native card nodes are displayed in a different order.
    await page.evaluate(()=>{
      room.game.updateCount++;
      room.game.players[0].items=[{id:1,modelId:59}];
      room.game.players[1].items=[{id:1,modelId:145},{id:2,modelId:145}];
      room.game.attacks=[{playerId:1,targetPlayerId:2,itemModelIds:[57],atk:10}];
      paintNative();document.querySelector('#main').append(document.querySelector('#native-card-2-1'));emit();
    });
    await advisor.locator('.best').filter({hasText:'Best move: Ice Armor → Ice Armor'}).waitFor();
    await page.locator('#native-card-2-1[data-gfi-advisor-label="1 · Best"]').waitFor();
    await page.locator('#native-card-2-2[data-gfi-advisor-label="2 · Best"]').waitFor();
    assert.equal(await marks.count(),2);
    assert.equal(await page.locator('#native-card-2-2').evaluate(n=>getComputedStyle(n,'::after').pointerEvents),'none');
    await page.evaluate(()=>emit({hasPendingWrites:true}));
    await advisor.locator('.best').filter({hasText:'confirmed live snapshot'}).waitFor();
    assert.equal(await marks.count(),0);
    await page.evaluate(()=>emit());
    await page.locator('#native-card-2-2[data-gfi-advisor-label="2 · Best"]').waitFor();
    // Broader screening is opt-in: show added candidates and the caution,
    // then restore the standard search without retaining stale highlights.
    const screenedFixture=JSON.parse(await fs.readFile(path.join(__dirname,'../tests/fixtures/advisor-revealed-hands.json'),'utf8'))[1];
    const explore=advisor.getByLabel('Explore more moves (experimental, slower)',{exact:true});
    assert.equal(await explore.isChecked(),false);
    await explore.check();
    await page.evaluate(f=>{
      room={game:{...f.state.decision,players:f.state.players,updateCount:f.state.updateCount}};
      paintNative();emit();
    },screenedFixture);
    await advisor.locator('.best').filter({hasText:'Best move:'}).waitFor();
    await advisor.getByText(/^Screened \d+ moves against the actual hands/).waitFor();
    await advisor.locator('.candidates .scores').filter({hasText:'Revealed-hand screening'}).first().waitFor();
    await advisor.locator('.notice').filter({hasText:'Experimental broader search'}).waitFor();
    assert.equal(await page.evaluate(()=>localStorage.getItem('godfield-advisor-expanded-v1')),'true');
    await explore.uncheck();
    await advisor.locator('.best').filter({hasText:'Best move:'}).waitFor();
    assert.equal(await advisor.locator('.candidates .scores').filter({hasText:'Revealed-hand screening'}).count(),0);
    assert.equal(await page.evaluate(()=>localStorage.getItem('godfield-advisor-expanded-v1')),'false');
    // Model changes rerun the same position and keep the recommendation UI.
    const modelChoice=advisor.getByLabel('Advisor model',{exact:true});
    assert.equal(await modelChoice.inputValue(),'original');
    await modelChoice.selectOption('fullinfo');
    await advisor.locator('.best.recommended').filter({hasText:'Best move:'}).waitFor();
    await advisor.locator('.notice').filter({hasText:'Retrained on full-information self-play'}).waitFor();
    assert.equal(await page.evaluate(()=>localStorage.getItem('godfield-advisor-model-v1')),'fullinfo');
    await explore.check();
    await advisor.locator('.best.recommended').filter({hasText:'Best move:'}).waitFor();
    await advisor.locator('.notice').filter({hasText:'Retrained on full-information self-play'}).waitFor();
    await advisor.locator('.notice').filter({hasText:'Experimental broader search'}).waitFor();
    await explore.uncheck();
    await page.evaluate(()=>{
      room.game.updateCount++;room.game.gf=10;room.game.attackTurnPlayerId=1;room.game.attacks=[];
      room.game.players=[1,2,3,4].map(id=>({id,name:'Player '+id,hp:40,mp:10,cp:20,team:0,curses:[],items:[{id:1,modelId:59},{id:2,modelId:145}]}));
      paintNative();emit();
    });
    await advisor.locator('.notice').filter({hasText:'Free-for-all scored below parity'}).waitFor();
    await modelChoice.selectOption('original');
    await advisor.locator('.best.recommended').filter({hasText:'Best move:'}).waitFor();
    assert.equal(await advisor.locator('.notice').filter({hasText:'Retrained on full-information self-play'}).isVisible(),false);
    await page.evaluate(()=>leave());await advisor.locator('.best').filter({hasText:'Waiting for a live game'}).waitFor();
    assert.equal(await marks.count(),0);
    assert.deepEqual(errors,[]);assert.ok(requests.every(url=>url.startsWith('https://godfield.net/')));
    console.log(`PASS (${mode}): solo duel defaults, actual WASM search, full hands, native card/target highlights, replacement and ambiguity, defense, purchase, stale cleanup, locale, privacy, clicks and mobile layout.`);
  }finally{await context?.close();await fs.rm(profile,{recursive:true,force:true});}
}
(async()=>{const arg=process.argv[2];if(process.argv.length>3||arg&&!['--all','--userscript'].includes(arg))throw Error('Usage: advisor-test.cjs [--all|--userscript]');for(const mode of arg==='--all'?['extension','userscript']:[arg==='--userscript'?'userscript':'extension'])await run(mode);})().catch(e=>{console.error(e);process.exitCode=1;});
