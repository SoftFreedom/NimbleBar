//! Check the Home Assistant connection from a terminal, without the bar:
//!
//! ```text
//! cargo run --example ha_probe -- http://homeassistant.local:8123 path\to\token.txt light.desk [toggle]
//! ```
//!
//! Prints every state change for the entities it's given. With `toggle` as
//! the last argument it toggles the first entity once it has connected.

use nimblebar::ha::Entity;
use nimblebar::ha_client::{self, Update};
use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::Arc;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let toggle = args.last().map(|a| a == "toggle").unwrap_or(false);
    if toggle {
        args.pop();
    }
    if args.len() < 3 {
        eprintln!("usage: ha_probe <Home Assistant's address> <token file> <entity>... [toggle]");
        std::process::exit(2);
    }
    let url = nimblebar::ws::parse_url(&args[0]).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2)
    });
    let token = std::fs::read_to_string(&args[1]).expect("read token file").trim().to_string();
    let entities: Vec<String> = args[2..].to_vec();

    let (tx, rx) = mpsc::channel();
    let handle = ha_client::start(
        url,
        token,
        entities.clone(),
        Arc::new(move |u| {
            let _ = tx.send(u);
        }),
    );
    let mut store: HashMap<String, Entity> = HashMap::new();
    let mut toggled = false;
    for u in rx {
        match u {
            Update::Connected => {
                println!("connected");
                if toggle && !toggled {
                    toggled = true;
                    handle.call(&entities[0], "toggle", None);
                }
            }
            Update::Disconnected(why) => println!("disconnected: {why}"),
            Update::CallFailed(e) => println!("call failed for {e}"),
            Update::States(changes) => {
                for c in changes {
                    let e = store.entry(c.entity.clone()).or_default();
                    e.apply(&c);
                    println!("{} = {:?} {}", c.entity, e.state, serde_json::Value::Object(e.attrs.clone()));
                }
            }
        }
    }
}
