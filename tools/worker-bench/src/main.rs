//! Runs a worker component the way the kernel's preview runs it (same world, wasmtime 51,
//! async bindings, a memory limit of 256 MiB, a fresh store per run) and prints timings.
//!
//! worker-bench <worker.wasm> <task.json> <runs> <out-dir> name=path…

use std::time::Instant;

use wasmtime::component::{Component, Linker, ResourceTable};
use wasmtime::{Config, Engine, ResourceLimiter, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

mod wit {
    wasmtime::component::bindgen!({
        path: "../../worker/wit",
        world: "worker",
        imports: { default: async | trappable },
        exports: { default: async },
    });
}
use wit::i3cm::worker::types::{Error as WError, InputRef, ToolFile, ToolResult};

const MAX_MEMORY: usize = 256 << 20;

struct State {
    table: ResourceTable,
    wasi: WasiCtx,
    inputs: Vec<(String, Vec<u8>)>,
    outputs: Vec<(String, String, Vec<u8>)>,
    memory: usize,
    peak: usize,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl ResourceLimiter for State {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _max: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = self.memory.saturating_sub(current).saturating_add(desired);
        if total > MAX_MEMORY {
            return Ok(false);
        }
        self.memory = total;
        self.peak = self.peak.max(total);
        Ok(true)
    }
    fn table_growing(&mut self, _c: usize, _d: usize, _m: Option<usize>) -> wasmtime::Result<bool> {
        Ok(true)
    }
}

fn werr(id: &str, d: &str) -> WError {
    WError {
        error_id: id.into(),
        description: d.into(),
        hint: None,
    }
}

impl wit::i3cm::worker::types::Host for State {}

impl wit::i3cm::worker::host::Host for State {
    async fn read_input(
        &mut self,
        name: String,
        offset: u64,
        len: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, WError>> {
        let Some((_, b)) = self.inputs.iter().find(|(n, _)| *n == name) else {
            return Ok(Err(werr("worker.unknown_input", "no input of that name")));
        };
        let start = offset.min(b.len() as u64) as usize;
        let end = (start + len.min(4 << 20) as usize).min(b.len());
        Ok(Ok(b[start..end].to_vec()))
    }
    async fn write_output(
        &mut self,
        name: String,
        media_type: String,
        bytes: Vec<u8>,
    ) -> wasmtime::Result<Result<(), WError>> {
        self.outputs.push((name, media_type, bytes));
        Ok(Ok(()))
    }
    async fn log(&mut self, line: String) -> wasmtime::Result<()> {
        eprintln!("log: {line}");
        Ok(())
    }
    async fn run_tool(
        &mut self,
        _t: String,
        _c: String,
        _a: Vec<String>,
        _e: Vec<(String, String)>,
        _f: Vec<ToolFile>,
        _s: u32,
    ) -> wasmtime::Result<Result<ToolResult, WError>> {
        Ok(Err(werr("worker.needs_tools", "no tools here")))
    }
    async fn fetch_tool_file(
        &mut self,
        _t: String,
        _p: String,
    ) -> wasmtime::Result<Result<Vec<u8>, WError>> {
        Ok(Err(werr("worker.needs_tools", "no tools here")))
    }
}

#[tokio::main]
async fn main() -> wasmtime::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wasm = std::fs::read(&args[0])?;
    let task = std::fs::read_to_string(&args[1])?;
    let runs: usize = args[2].parse()?;
    let out_dir = std::path::PathBuf::from(&args[3]);
    let inputs: Vec<(String, Vec<u8>)> = args[4..]
        .iter()
        .map(|a| {
            let (n, p) = a.split_once('=').expect("name=path");
            (n.to_string(), std::fs::read(p).expect("input"))
        })
        .collect();

    let mut cfg = Config::new();
    cfg.epoch_interruption(true);
    let engine = Engine::new(&cfg)?;
    let t = Instant::now();
    let component = Component::new(&engine, &wasm)?;
    println!("compile: {:?} ({} bytes wasm)", t.elapsed(), wasm.len());
    let t = Instant::now();
    let serialized = component.serialize()?;
    println!(
        "serialize: {:?} ({} bytes precompiled)",
        t.elapsed(),
        serialized.len()
    );
    let t = Instant::now();
    let component = unsafe { Component::deserialize(&engine, &serialized)? };
    println!("load precompiled: {:?}", t.elapsed());

    let mut linker: Linker<State> = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
    wit::Worker::add_to_linker::<_, wasmtime::component::HasSelf<_>>(&mut linker, |s| s)?;
    let pre = wit::WorkerPre::new(linker.instantiate_pre(&component)?)?;

    let refs: Vec<InputRef> = inputs
        .iter()
        .map(|(n, b)| InputRef {
            name: n.clone(),
            media_type: String::new(),
            size: b.len() as u64,
        })
        .collect();
    for i in 0..runs {
        let state = State {
            table: ResourceTable::new(),
            wasi: WasiCtx::builder().build(),
            inputs: inputs.clone(),
            outputs: vec![],
            memory: 0,
            peak: 0,
        };
        let mut store = Store::new(&engine, state);
        store.limiter(|s| s);
        store.set_epoch_deadline(u64::MAX / 2);
        let t = Instant::now();
        let inst = pre.instantiate_async(&mut store).await?;
        let t_inst = t.elapsed();
        let res = inst.call_run(&mut store, &task, &refs).await?;
        let total = t.elapsed();
        let st = store.into_data();
        match res {
            Ok(out) => {
                println!(
                    "run {i}: instantiate {t_inst:?}, total {total:?}, peak memory {} MiB, metrics {:?}",
                    st.peak >> 20,
                    out.metrics
                );
                for (n, _, b) in &st.outputs {
                    std::fs::write(out_dir.join(n), b)?;
                }
            }
            Err(e) => {
                println!(
                    "run {i}: error {} {} {:?}",
                    e.error_id, e.description, e.hint
                );
            }
        }
    }
    Ok(())
}
