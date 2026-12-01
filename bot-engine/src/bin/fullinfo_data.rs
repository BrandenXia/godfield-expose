//! Checkpointed, outcome-labelled full-information search self-play.
use gfcore::{
    cards::Catalog,
    game::{Game, Pool},
    policy,
    rng::Rng,
    value::{card_lists, features},
};
use godfield_advisor::decision;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};

fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert!(
        a.len() == 7,
        "catalog output games seed duel|ffa|team threads"
    );
    let cat = Arc::new(Catalog::load(&a[1]).unwrap());
    let pool = Arc::new(Pool::new(&cat, cat.supported_pool()));
    let out = PathBuf::from(&a[2]);
    std::fs::create_dir_all(&out).unwrap();
    let games: usize = a[3].parse().unwrap();
    let seed: u64 = a[4].parse().unwrap();
    let mode = &a[5];
    assert!(["duel", "ffa", "team"].contains(&mode.as_str()));
    let threads: usize = a[6].parse().unwrap();
    assert!(games > 0 && threads > 0);
    let jobs = games.div_ceil(32);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let cat = cat.clone();
            let pool = pool.clone();
            let out = &out;
            let next = &next;
            let done = &done;
            scope.spawn(move||loop{
        let j=next.fetch_add(1,Ordering::Relaxed);if j>=jobs{break;}
        let base=out.join(format!("{mode}-{}",seed+(j*32) as u64));let manifest=base.with_extension("json");
        let count=(games-j*32).min(32);
        if manifest.exists(){
            let v:serde_json::Value=serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
            assert_eq!(v["games"],count);assert_eq!(v["schema"],1);done.fetch_add(1,Ordering::Relaxed);continue;
        }
        let mut rows=vec![];let mut cards=vec![];let mut groups=vec![];let mut completed=0;let mut errors=std::collections::BTreeMap::new();
        for s in seed+(j*32) as u64..seed+(j*32+count) as u64{
            let n=if mode=="duel"{2}else{4};
            let mut g=Game::new(cat.clone(),pool.clone(),n,s,Some(150)).unwrap();
            if mode=="team"{for (i,p) in g.players.iter_mut().enumerate(){p.team=1+(i%2) as i64;}}
            let mut rng=Rng::seeded(s^0x44415441);let mut samples=vec![];let mut failed=None;
            for _ in 0..2000{
                if g.over{break;}
                if g.queue.is_empty()&&rng.random()<0.15{
                    for i in g.living(){samples.push((i,features(&g,i),card_lists(&g,i)));}
                }
                let me=g.awaiting();let mut cfg=decision::config(&g,me);cfg.k=8;cfg.worlds=8;
                let command=if rng.random()<0.05{
                    let r=policy::ranked_with(&g,me,4,&cfg.params);r[rng.below(r.len())].1.clone()
                }else{let d=decision::decide_with_config(&g,false,&cfg);d.ranked[d.chosen].1.clone()};
                if let Err(e)=g.step(me,&command){failed=Some(format!("{e:?}"));break;}
            }
            if let Some(e)=failed{*errors.entry(e).or_insert(0usize)+=1;continue;}
            if !g.over{*errors.entry("decision cap".into()).or_insert(0)+=1;continue;}
            completed+=1;let winners=g.winners();
            for(i,f,t)in samples{
                let y:f32=if winners.is_empty(){0.5}else if winners.iter().any(|&w|g.allied(w,i)){1.0}else{0.0};
                rows.extend(y.to_le_bytes());for x in f{rows.extend(x.to_le_bytes());}
                for p in t{for c in p{cards.extend(c.to_le_bytes());}}
                groups.extend(s.to_le_bytes());
            }
        }
        // The manifest is the commit marker. A missing marker makes a partial
        // shard safe to regenerate with the same deterministic seeds.
        std::fs::write(base.with_extension("bin"),&rows).unwrap();
        std::fs::write(base.with_extension("cards"),cards).unwrap();
        std::fs::write(base.with_extension("games"),groups).unwrap();
        let meta=json!({"schema":1,"mode":mode,"seed":seed+(j*32) as u64,"games":count,"completed":completed,"errors":errors,"rows":rows.len()/564,"features":140,"slots":20,"oracle":2,"worlds":8,"candidates":8,"sampleRate":0.15,"exploration":0.05});
        std::fs::write(&manifest,serde_json::to_vec_pretty(&meta).unwrap()).unwrap();
        let n=done.fetch_add(1,Ordering::Relaxed)+1;
        eprintln!("{mode}: {n}/{jobs} shards, {:.1}s",start.elapsed().as_secs_f64());
    });
        }
    });
}
