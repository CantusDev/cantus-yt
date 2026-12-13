use rquickjs::{Context, Function, Object, Runtime};
use tokio::sync::mpsc;

use crate::cipher::types::{CipherError, SolveResult, WorkerMessage};

const SOLVER_BUNDLE: &str = include_str!("../../cipher.bundle.js");

pub fn start_worker_thread(mut rx: mpsc::Receiver<WorkerMessage>) -> Result<(), CipherError> {
    std::thread::Builder::new()
        .name("quickjs-cipher-worker".into())
        .spawn(move || {
            let runtime = match Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("ERROR cantus-yt: quickjs: failed creating quickjs runtime: {e}");
                    return;
                }
            };

            let context = match Context::full(&runtime) {
                Ok(ctx) => ctx,
                Err(e) => {
                    eprintln!("ERROR cantus-yt: quickjs: failed creating quickjs context: {e}");
                    return;
                }
            };

            let eval_res = context.with(|ctx| {
                if let Err(e) = ctx.eval::<(), _>(
                    r"
                    if (typeof globalThis.structuredClone !== 'function') {
                        globalThis.structuredClone = function(obj) {
                            return JSON.parse(JSON.stringify(obj));
                        };
                    }
                    if (typeof globalThis.setTimeout !== 'function') {
                        globalThis.setTimeout = function(fn, ms) { return 1; };
                        globalThis.clearTimeout = function(id) {};
                    }
                    ",
                ) {
                    return Err(format!("failed installing polyfills: {e}"));
                }

                if let Err(e) = ctx.eval::<(), _>(SOLVER_BUNDLE) {
                    let err_msg = ctx
                        .catch()
                        .as_exception()
                        .map_or_else(|| format!("{e}"), |exc| format!("{e}: {exc}"));
                    return Err(err_msg);
                }
                Ok(())
            });

            if let Err(e) = eval_res {
                eprintln!("ERROR cantus-yt: quickjs: failed evaluating solver bundle: {e}");
                return;
            }

            while let Some(msg) = rx.blocking_recv() {
                dispatch_message(&context, msg);
            }
        })
        .map_err(|e| CipherError::JsError(format!("failed spawning worker thread: {e}")))?;

    Ok(())
}

fn dispatch_message(context: &Context, msg: WorkerMessage) {
    match msg {
        WorkerMessage::Cipher {
            player_code,
            n_param,
            sig,
            respond_to,
        } => {
            let res = context.with(|ctx| -> Result<SolveResult, CipherError> {
                let solve_cipher_fn: Function = ctx.globals().get("solve_cipher").map_err(|e| {
                    CipherError::JsError(format!("missing solve_cipher function: {e}"))
                })?;

                let out: Object = solve_cipher_fn
                    .call((player_code.as_str(), n_param, sig))
                    .map_err(|e| {
                        let exc = ctx
                            .catch()
                            .as_exception()
                            .map(|ex| ex.message().unwrap_or_default());
                        CipherError::JsError(format!("solve_cipher failed: {e:?}, exc: {exc:?}"))
                    })?;

                let mode: String = out.get("mode").unwrap_or_else(|_| "unknown".to_string());
                let n: Option<String> = out.get("n").ok();
                let sig: Option<String> = out.get("sig").ok();
                let resolved_url: Option<String> = out.get("resolved_url").ok();

                Ok(SolveResult {
                    mode,
                    n,
                    sig,
                    resolved_url,
                })
            });

            let _ = respond_to.send(res);
        }
        WorkerMessage::Eval {
            player_code,
            stream_url,
            respond_to,
        } => {
            let res = context.with(|ctx| -> Result<String, CipherError> {
                let solve_eval_fn: Function = ctx.globals().get("solve_eval").map_err(|e| {
                    CipherError::JsError(format!("missing solve_eval function: {e}"))
                })?;

                let out: Object = solve_eval_fn.call((player_code, stream_url)).map_err(|e| {
                    let exc = ctx
                        .catch()
                        .as_exception()
                        .map(|ex| ex.message().unwrap_or_default());
                    CipherError::JsError(format!("solve_eval failed: {e:?}, exc: {exc:?}"))
                })?;

                let resolved: String = out.get("resolved_url").map_err(|e| {
                    CipherError::JsError(format!("missing resolved_url in eval result: {e}"))
                })?;
                Ok(resolved)
            });

            let _ = respond_to.send(res);
        }
    }
}
