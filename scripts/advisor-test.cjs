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
        <script>
        window.clicks=0;window.subscriptions=0;window.deliver=null;window.lastSnapshot=null;
        document.getElementById('play').onclick=()=>clicks++;
        window.firebase={onSnapshot(ref,next){subscriptions++;deliver=next;return()=>{};}};
        window.leave=firebase.onSnapshot({path:'modes/private/rooms/advisor'},s=>lastSnapshot=s);
        window.room={game:{gf:10,updateCount:10,updatedAt:{seconds:100,nanoseconds:0},attackTurnPlayerId:1,attacks:[],tiebreakGF:100,players:[
          {id:1,name:'You',hp:40,mp:10,cp:20,team:0,curses:['dream','fog'],items:[{id:1,modelId:57,fakeModelId:3},{id:2,modelId:145}]},
          {id:2,name:'Opponent',hp:5,mp:10,cp:20,team:0,items:[{id:1,modelId:59}],userId:'private-account'}]}};
        window.emit=(metadata={})=>deliver({data:()=>room,metadata});emit();
        </script></body></html>`});
    });
    await page.goto('https://godfield.net/?lang=en');
    const advisor=page.locator('#godfield-move-advisor');
    await advisor.locator('.best').filter({hasText:'Best move: God Sword'}).waitFor({timeout:15000}).catch(async error=>{
      console.error({mode,advisor:await advisor.locator('.best').textContent({timeout:1000}).catch(()=>null),errors,consoleErrors});throw error;
    });
    await advisor.getByText('Target: Opponent (player 2)',{exact:true}).first().waitFor();
    assert.match(await advisor.locator('.notice').innerText(),/Fog is active/);
    await page.getByRole('button',{name:'Game action',exact:true}).click();assert.equal(await page.evaluate(()=>clicks),1);
    assert.equal(await page.evaluate(()=>subscriptions),1);
    assert.equal(await page.evaluate(()=>lastSnapshot.data()===room&&room.game.players[0].items[0].fakeModelId===3),true);
    await advisor.getByText('Alternatives & full information',{exact:true}).click();
    assert.ok(await advisor.locator('.candidates li').count()>1);
    await advisor.locator('.player summary').filter({hasText:'Opponent'}).click();
    await advisor.locator('.player').filter({hasText:'Opponent'}).getByRole('group',{name:'Torch',exact:true}).waitFor();
    assert.ok(!(await advisor.innerText()).includes('private-account'));
    // Locale changes use the same analyzed move, rendered in the new language.
    const inspector=page.locator('#godfield-room-inspector');
    await inspector.getByRole('button',{name:'Expand inspector',exact:true}).click();
    await inspector.getByLabel('Item language').selectOption('ja');
    await advisor.locator('.best').filter({hasText:'神の剣'}).waitFor();
    await inspector.getByLabel('Item language').selectOption('en');
    await inspector.getByRole('button',{name:'Collapse inspector',exact:true}).click();
    // Rapid updates must never leave an older actor/phase recommendation on screen.
    await page.evaluate(()=>{room.game.updateCount++;emit();room.game.updateCount++;room.game.players[1].items=[{id:1,modelId:180}];room.game.attacks=[{playerId:1,targetPlayerId:2,itemModelIds:[57],atk:30}];emit();});
    await advisor.locator('.status').filter({hasText:'Opponent · Defense · update 12'}).waitFor();
    await advisor.locator('.best').filter({hasText:'Best move: God Shield'}).waitFor();
    await page.evaluate(()=>{room.game.updateCount++;room.game.players[0].cp=0;room.game.attacks=[{playerId:1,targetPlayerId:2,itemModelIds:[5],buyingItemModelId:57}];emit();});
    await advisor.locator('.best').filter({hasText:'Best move: Decline God Sword'}).waitFor();
    // Cached state clears the result, and confirmed state recomputes it.
    await page.evaluate(()=>emit({fromCache:true}));await advisor.locator('.best').filter({hasText:'confirmed live snapshot'}).waitFor();
    assert.equal(await advisor.locator('.candidates li').count(),0);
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
    await fs.mkdir('test-results',{recursive:true});await page.screenshot({path:`test-results/advisor-mobile-${mode}.png`});
    await page.setViewportSize({width:1280,height:900});await page.screenshot({path:`test-results/advisor-${mode}.png`});
    await page.evaluate(()=>leave());await advisor.waitFor({state:'hidden'});
    assert.deepEqual(errors,[]);assert.ok(requests.every(url=>url.startsWith('https://godfield.net/')));
    console.log(`PASS (${mode}): actual WASM search, full opponent hands, Dream IDs, Fog notice, defense, purchase, stale/cached data, live updates, locale, privacy, game clicks, collapse and mobile layout.`);
  }finally{await context?.close();await fs.rm(profile,{recursive:true,force:true});}
}
(async()=>{const arg=process.argv[2];if(process.argv.length>3||arg&&!['--all','--userscript'].includes(arg))throw Error('Usage: advisor-test.cjs [--all|--userscript]');for(const mode of arg==='--all'?['extension','userscript']:[arg==='--userscript'?'userscript':'extension'])await run(mode);})().catch(e=>{console.error(e);process.exitCode=1;});
