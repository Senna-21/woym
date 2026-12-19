// SPDX-License-Identifier: MIT OR GPL-2.0-only
#![no_std]
#![no_main]

use aya_ebpf::{
    bindings::bpf_pidns_info,
    helpers::{
        bpf_get_current_pid_tgid, bpf_get_ns_current_pid_tgid, bpf_probe_read_user_str_bytes,
    },
    macros::{map, tracepoint},
    maps::{Array, HashMap, RingBuf},
    programs::TracePointContext,
};

// The kernel reads this section to allow GPL-only helpers. "Dual MIT/GPL" is
// on its list of GPL-compatible licenses and matches the crate's license.
#[unsafe(link_section = "license")]
#[unsafe(no_mangle)]
static LICENSE: [u8; 13] = *b"Dual MIT/GPL\0";

#[map]
static TASKS: HashMap<u32, u32> = HashMap::with_max_entries(4096, 0);

#[map]
static START: HashMap<u32, u32> = HashMap::with_max_entries(1, 0);

// The kernel's no-fault string read can miss a page that open later faults in.
#[map]
static RETRY: HashMap<u32, u64> = HashMap::with_max_entries(4096, 0);

#[map]
static NAMESPACE: Array<u64> = Array::with_max_entries(2, 0);

#[map]
static EVENTS: RingBuf = RingBuf::with_byte_size(1 << 22, 0);

#[map]
static LOST: Array<u32> = Array::with_max_entries(1, 0);

#[map]
static CHILD_OFFSET: Array<u32> = Array::with_max_entries(1, 0);

#[repr(C)]
struct Event {
    tid: u32,
    kind: u32,
    value: i64,
    path: [u8; 256],
}

fn lost() {
    if let Some(ptr) = LOST.get_ptr_mut(0) {
        unsafe { *ptr = 1 };
    }
}

#[inline(always)]
fn current() -> Option<u32> {
    let tid = bpf_get_current_pid_tgid() as u32;
    TASKS.get_ptr(tid).map(|_| tid)
}

#[tracepoint]
pub fn fork(ctx: TracePointContext) -> u32 {
    if current().is_some() {
        let offset = CHILD_OFFSET.get(0).copied().unwrap_or(0);
        let child = unsafe { ctx.read_at::<u32>(offset as usize) };
        match child {
            Ok(id) if id != 0 && TASKS.insert(&id, &1, 0).is_ok() => {}
            _ => lost(),
        }
    }
    0
}

#[tracepoint]
pub fn exit_task(_: TracePointContext) -> u32 {
    if let Some(id) = current() {
        let _ = TASKS.remove(&id);
        let _ = RETRY.remove(&id);
    }
    0
}

#[inline(always)]
fn emit(ctx: TracePointContext, kind: u32) -> u32 {
    let Some(tid) = current() else { return 0 };
    let Some(mut entry) = EVENTS.reserve::<Event>(0) else {
        lost();
        return 0;
    };
    let out = entry.as_mut_ptr();
    // Only validated 64-bit tracepoint layouts are attached by the loader.
    unsafe {
        (*out).tid = tid;
        (*out).kind = if kind == 6 { 3 } else { kind };
        (*out).value = 0;
        (*out).path = [0; 256];
        if kind == 1 || kind == 3 || kind == 6 {
            let offset = if kind == 3 { 24 } else { 16 };
            let ptr = ctx
                .read_at::<*const u8>(offset)
                .unwrap_or(core::ptr::null());
            if kind == 6 {
                let flags = ctx.read_at::<u64>(24).unwrap_or(1);
                (*out).value = ((flags << 32) | (-100i32 as u32 as u64)) as i64;
            } else if kind == 3 {
                let dir = ctx.read_at::<u64>(16).unwrap_or(0);
                let flags = ctx.read_at::<u64>(32).unwrap_or(1);
                (*out).value = ((flags << 32) | (dir & 0xffffffff)) as i64;
            }
            // A full buffer may have been truncated. Never guess a provider from it.
            if !matches!(bpf_probe_read_user_str_bytes(ptr, &mut (*out).path), Ok(s) if s.len() < 255)
            {
                (*out).path[0] = 0;
                if kind != 1 && RETRY.insert(&tid, &(ptr as u64), 0).is_err() {
                    lost();
                }
            }
        } else if kind != 5 {
            (*out).value = ctx.read_at::<i64>(16).unwrap_or(-1);
            if kind == 4 {
                if let Some(address) = RETRY.get_ptr(tid) {
                    if (*out).value >= 0
                        && !matches!(bpf_probe_read_user_str_bytes(*address as *const u8, &mut (*out).path), Ok(s) if s.len()<255)
                    {
                        lost();
                        (*out).path[0] = 0;
                    }
                    let _ = RETRY.remove(&tid);
                }
            }
        }
    }
    entry.submit(0);
    0
}

#[tracepoint]
pub fn exec_enter(ctx: TracePointContext) -> u32 {
    // WSL's userspace PID is local to the distro. Translate only the gated
    // launch, then follow kernel TIDs consistently across fork and exit.
    let mut info = bpf_pidns_info { pid: 0, tgid: 0 };
    let dev = NAMESPACE.get(0).copied().unwrap_or(0);
    let ino = NAMESPACE.get(1).copied().unwrap_or(0);
    if unsafe {
        bpf_get_ns_current_pid_tgid(
            dev,
            ino,
            &mut info,
            core::mem::size_of::<bpf_pidns_info>() as u32,
        )
    } == 0
        && START.remove(&info.pid).is_ok()
    {
        let tid = bpf_get_current_pid_tgid() as u32;
        if TASKS.insert(&tid, &1, 0).is_err() {
            lost();
        }
    }
    emit(ctx, 1)
}
#[tracepoint]
pub fn exec_exit(ctx: TracePointContext) -> u32 {
    emit(ctx, 2)
}
#[tracepoint]
pub fn legacy_open(ctx: TracePointContext) -> u32 {
    emit(ctx, 6)
}
#[tracepoint]
pub fn open_enter(ctx: TracePointContext) -> u32 {
    emit(ctx, 3)
}
#[tracepoint]
pub fn open_exit(ctx: TracePointContext) -> u32 {
    emit(ctx, 4)
}
#[tracepoint]
pub fn unsupported(ctx: TracePointContext) -> u32 {
    emit(ctx, 5)
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
