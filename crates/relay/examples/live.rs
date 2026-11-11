//! Deploy check: a PC and a phone meet on a live relay and talk end to end, through whatever
//! stands in front of it (a tunnel, a proxy). Nothing is kept: the keys are drawn for this run.
//!
//! `powershell -File tools/cargo.ps1 run -p relay --example live -- [wss://relay.noalpa.com]`

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_relay::client::{
    Admission, PcEndpoint, PcOptions, PcStatus, PhoneOptions, Roster, connect_phone,
};
use alpaa_relay::e2e::{KeyPair, PcIdentity};
use alpaa_relay::wire;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(20);

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let relay = std::env::args()
        .nth(1)
        .unwrap_or_else(|| wire::DEFAULT_RELAY.to_string());
    let id = PcIdentity::generate()?;
    let roster = Arc::new(Roster::new());
    let admission: Arc<dyn Admission> = roster.clone();
    let options = PcOptions {
        relay: relay.clone(),
        ..PcOptions::default()
    };
    let mut pc = PcEndpoint::start(id.clone(), admission, options);

    let started = Instant::now();
    let mut status = pc.status();
    let reached = *timeout(
        WAIT,
        status.wait_for(|s| matches!(s, PcStatus::Online | PcStatus::BadAddress)),
    )
    .await??;
    if reached == PcStatus::BadAddress {
        return Err(format!("not a relay address: {relay}").into());
    }
    println!("PC online on {relay} in {:?}", started.elapsed());

    let phone = KeyPair::generate()?;
    let session = id.session_for(&relay);
    let pc_key = id.key.public();
    let phone_options = PhoneOptions::default();
    let token = roster.issue()?;
    let started = Instant::now();
    let (joined, accepted) = tokio::join!(
        connect_phone(
            &relay,
            &session,
            &pc_key,
            &phone,
            Some(&token),
            &phone_options,
        ),
        timeout(WAIT, pc.accept()),
    );
    let mut on_phone = joined?;
    let mut on_pc = accepted?.ok_or("the PC endpoint stopped")?;
    if !on_pc.newly_paired || on_pc.phone != phone.public() {
        return Err("the PC did not see the phone it paired".into());
    }
    println!("phone paired in {:?}", started.elapsed());

    let started = Instant::now();
    on_phone.send(b"ping".to_vec()).await?;
    if timeout(WAIT, on_pc.channel.recv()).await?? != b"ping" {
        return Err("phone to PC: wrong bytes".into());
    }
    on_pc.channel.send(b"pong".to_vec()).await?;
    if timeout(WAIT, on_phone.recv()).await?? != b"pong" {
        return Err("PC to phone: wrong bytes".into());
    }
    println!("round trip in {:?}", started.elapsed());

    // Several records each way.
    let big: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 256) as u8).collect();
    let started = Instant::now();
    on_pc.channel.send(big.clone()).await?;
    if timeout(WAIT, on_phone.recv()).await?? != big {
        return Err("300 KB to the phone: wrong bytes".into());
    }
    on_phone.send(big.clone()).await?;
    if timeout(WAIT, on_pc.channel.recv()).await?? != big {
        return Err("300 KB to the PC: wrong bytes".into());
    }
    println!("300 KB each way in {:?}", started.elapsed());

    // A known phone comes back without a token.
    drop(on_phone);
    let started = Instant::now();
    let (joined, accepted) = tokio::join!(
        connect_phone(&relay, &session, &pc_key, &phone, None, &phone_options,),
        timeout(WAIT, pc.accept()),
    );
    let again = joined?;
    let mut on_pc = accepted?.ok_or("the PC endpoint stopped")?;
    if on_pc.newly_paired {
        return Err("a known phone was taken for a new one".into());
    }
    again.send(b"back".to_vec()).await?;
    if timeout(WAIT, on_pc.channel.recv()).await?? != b"back" {
        return Err("known phone: wrong bytes".into());
    }
    println!("known phone back in {:?}", started.elapsed());
    println!("ok");
    Ok(())
}
