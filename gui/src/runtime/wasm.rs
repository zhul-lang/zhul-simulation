//! L2 进程内 WebAssembly（MVP）沙箱运行时（纯 Rust `std` 实现，零外部依赖、零 `unsafe`）。
//!
//! 严格安全与执行边界：
//! - `E-Y4010`：仅允许导入 `"env"` 命名空间下的 7 个宿主白名单函数，拒绝一切 WASI/系统调用导入；
//! - `E-Y4011`：若导出 `zs_abi_version() -> i32`，必须返回 `1`；
//! - 线性内存上限 16 页（1 MiB），越界读写立即 Trap；
//! - 指令燃料预算（`DEFAULT_FUEL = 100_000`），死循环立即 Trap 而不阻塞宿主。

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

pub const DEFAULT_FUEL: u64 = 100_000;
pub const PAGE_SIZE: usize = 65_536;
pub const MAX_MEMORY_PAGES: u32 = 16;
const MAX_CALL_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmError {
    InvalidBinary(String),
    SandboxViolation(String),
    Trap(String),
}

impl fmt::Display for WasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WasmError::InvalidBinary(m) => write!(f, "Invalid WASM binary: {m}"),
            WasmError::SandboxViolation(m) => write!(f, "{m}"),
            WasmError::Trap(m) => write!(f, "WASM trap: {m}"),
        }
    }
}

impl std::error::Error for WasmError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ValType {
    I32,
    I64,
    F32,
    F64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Val {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
}

impl Val {
    fn default_for(ty: ValType) -> Self {
        match ty {
            ValType::I32 => Val::I32(0),
            ValType::I64 => Val::I64(0),
            ValType::F32 => Val::F32(0.0),
            ValType::F64 => Val::F64(0.0),
        }
    }

    fn as_i32(self) -> Result<i32, WasmError> {
        match self {
            Val::I32(v) => Ok(v),
            _ => Err(WasmError::Trap("type mismatch: expected i32".into())),
        }
    }

    fn as_i64(self) -> Result<i64, WasmError> {
        match self {
            Val::I64(v) => Ok(v),
            _ => Err(WasmError::Trap("type mismatch: expected i64".into())),
        }
    }

    fn as_f32(self) -> Result<f32, WasmError> {
        match self {
            Val::F32(v) => Ok(v),
            _ => Err(WasmError::Trap("type mismatch: expected f32".into())),
        }
    }

    fn as_f64(self) -> Result<f64, WasmError> {
        match self {
            Val::F64(v) => Ok(v),
            _ => Err(WasmError::Trap("type mismatch: expected f64".into())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FuncType {
    params: Vec<ValType>,
    results: Vec<ValType>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum HostFn {
    PinRead,
    ParamRead,
    CtrlRead,
    StateRead,
    StateWrite,
    PinWrite,
    TimeMs,
}

#[allow(dead_code)]
impl HostFn {
    fn from_import(module: &str, name: &str, sig: &FuncType) -> Result<Self, WasmError> {
        if module != "env" {
            return Err(WasmError::SandboxViolation(format!(
                "E-Y4010: forbidden import module `{module}::{name}` (only `env` allowlist permitted)"
            )));
        }
        let (host, exp_params, exp_results): (HostFn, &[ValType], &[ValType]) = match name {
            "pin_read" => (HostFn::PinRead, &[ValType::I32, ValType::I32], &[ValType::F64]),
            "param_read" => (HostFn::ParamRead, &[ValType::I32, ValType::I32], &[ValType::F64]),
            "ctrl_read" => (HostFn::CtrlRead, &[ValType::I32, ValType::I32], &[ValType::F64]),
            "state_read" => (HostFn::StateRead, &[ValType::I32, ValType::I32], &[ValType::F64]),
            "state_write" => (HostFn::StateWrite, &[ValType::I32, ValType::I32, ValType::F64], &[]),
            "pin_write" => (HostFn::PinWrite, &[ValType::I32, ValType::I32, ValType::F64], &[]),
            "time_ms" => (HostFn::TimeMs, &[], &[ValType::F64]),
            other => {
                return Err(WasmError::SandboxViolation(format!(
                    "E-Y4010: forbidden host import `env::{other}`"
                )));
            }
        };
        if sig.params != exp_params || sig.results != exp_results {
            return Err(WasmError::SandboxViolation(format!(
                "E-Y4010: import `env::{name}` signature mismatch"
            )));
        }
        Ok(host)
    }
}

#[derive(Debug, Clone)]
enum BlockType {
    Empty,
    Val,
}

impl BlockType {
    fn arity(&self) -> usize {
        match self {
            BlockType::Empty => 0,
            BlockType::Val => 1,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
enum Instr {
    Unreachable,
    Nop,
    Block { ty: BlockType, end_pc: usize },
    Loop { ty: BlockType, end_pc: usize },
    If { ty: BlockType, else_pc: Option<usize>, end_pc: usize },
    Else { end_pc: usize },
    End,
    Br(u32),
    BrIf(u32),
    BrTable(Vec<u32>, u32),
    Return,
    Call(u32),
    Drop,
    Select,
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    GlobalGet(u32),
    GlobalSet(u32),
    I32Load(u32),
    I64Load(u32),
    F32Load(u32),
    F64Load(u32),
    I32Load8S(u32),
    I32Load8U(u32),
    I32Load16S(u32),
    I32Load16U(u32),
    I32Store(u32),
    I64Store(u32),
    F32Store(u32),
    F64Store(u32),
    I32Store8(u32),
    I32Store16(u32),
    MemorySize,
    MemoryGrow,
    I32Const(i32),
    I64Const(i64),
    F32Const(f32),
    F64Const(f64),
    I32Eqz,
    I32Eq,
    I32Ne,
    I32LtS,
    I32LtU,
    I32GtS,
    I32GtU,
    I32LeS,
    I32LeU,
    I32GeS,
    I32GeU,
    I64Eqz,
    I64Eq,
    I64Ne,
    I64LtS,
    I64LtU,
    I64GtS,
    I64GtU,
    I64LeS,
    I64LeU,
    I64GeS,
    I64GeU,
    F32Eq,
    F32Ne,
    F32Lt,
    F32Gt,
    F32Le,
    F32Ge,
    F64Eq,
    F64Ne,
    F64Lt,
    F64Gt,
    F64Le,
    F64Ge,
    I32Clz,
    I32Ctz,
    I32Popcnt,
    I32Add,
    I32Sub,
    I32Mul,
    I32DivS,
    I32DivU,
    I32RemS,
    I32RemU,
    I32And,
    I32Or,
    I32Xor,
    I32Shl,
    I32ShrS,
    I32ShrU,
    I32Rotl,
    I32Rotr,
    I64Add,
    I64Sub,
    I64Mul,
    I64DivS,
    I64DivU,
    I64RemS,
    I64RemU,
    I64And,
    I64Or,
    I64Xor,
    I64Shl,
    I64ShrS,
    I64ShrU,
    I64Rotl,
    I64Rotr,
    F32Abs,
    F32Neg,
    F32Ceil,
    F32Floor,
    F32Trunc,
    F32Nearest,
    F32Sqrt,
    F32Add,
    F32Sub,
    F32Mul,
    F32Div,
    F32Min,
    F32Max,
    F32Copysign,
    F64Abs,
    F64Neg,
    F64Ceil,
    F64Floor,
    F64Trunc,
    F64Nearest,
    F64Sqrt,
    F64Add,
    F64Sub,
    F64Mul,
    F64Div,
    F64Min,
    F64Max,
    F64Copysign,
    I32WrapI64,
    I32TruncF32S,
    I32TruncF32U,
    I32TruncF64S,
    I32TruncF64U,
    I64ExtendI32S,
    I64ExtendI32U,
    F32ConvertI32S,
    F32ConvertI32U,
    F32DemoteF64,
    F64ConvertI32S,
    F64ConvertI32U,
    F64ConvertI64S,
    F64ConvertI64U,
    F64PromoteF32,
    I32ReinterpretF32,
    I64ReinterpretF64,
    F32ReinterpretI32,
    F64ReinterpretI64,
}

#[derive(Debug, Clone)]
struct FuncBody {
    type_idx: u32,
    locals: Vec<ValType>,
    code: Vec<Instr>,
}

#[derive(Debug, Clone)]
struct GlobalDecl {
    #[allow(dead_code)]
    ty: ValType,
    mutable: bool,
    init: Val,
}

#[derive(Debug, Clone)]
struct DataSegment {
    offset: u32,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct WasmModule {
    types: Vec<FuncType>,
    imports: Vec<(u32, HostFn)>,
    funcs: Vec<FuncBody>,
    mem_min_pages: u32,
    mem_max_pages: u32,
    globals: Vec<GlobalDecl>,
    exports: BTreeMap<String, u32>, // exported func name -> func idx
    data: Vec<DataSegment>,
    start_func: Option<u32>,
}

#[allow(dead_code)]
impl WasmModule {
    pub fn from_file(path: &Path) -> Result<Self, WasmError> {
        let bytes = std::fs::read(path)
            .map_err(|e| WasmError::InvalidBinary(format!("cannot read {}: {e}", path.display())))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, WasmError> {
        if bytes.len() < 8 || &bytes[0..4] != b"\0asm" || bytes[4..8] != [1, 0, 0, 0] {
            return Err(WasmError::InvalidBinary("bad WASM magic or version".into()));
        }
        let mut r = Reader::new(&bytes[8..]);
        let mut types = Vec::new();
        let mut imports = Vec::new();
        let mut func_type_idxs = Vec::new();
        let mut mem_min_pages = 1u32;
        let mut mem_max_pages = MAX_MEMORY_PAGES;
        let mut has_memory = false;
        let mut globals = Vec::new();
        let mut exports = BTreeMap::new();
        let mut start_func = None;
        let mut funcs = Vec::new();
        let mut data = Vec::new();

        while !r.eof() {
            let sec_id = r.read_u8()?;
            let sec_len = r.read_u32_leb()? as usize;
            let sec_bytes = r.read_bytes(sec_len)?;
            let mut sr = Reader::new(sec_bytes);

            match sec_id {
                0 => {
                    // Custom section: skip
                }
                1 => {
                    // Type section
                    let count = checked_count(sr.read_u32_leb()?, sr.remaining(), 3, 65_536, "type")?;
                    for _ in 0..count {
                        let tag = sr.read_u8()?;
                        if tag != 0x60 {
                            return Err(WasmError::InvalidBinary(format!("unsupported type tag 0x{tag:02X}")));
                        }
                        let np = checked_count(sr.read_u32_leb()?, sr.remaining(), 1, 1024, "type params")?;
                        let mut params = Vec::with_capacity(np);
                        for _ in 0..np {
                            params.push(parse_valtype(sr.read_u8()?)?);
                        }
                        let nr = checked_count(sr.read_u32_leb()?, sr.remaining(), 1, 1024, "type results")?;
                        let mut results = Vec::with_capacity(nr);
                        for _ in 0..nr {
                            results.push(parse_valtype(sr.read_u8()?)?);
                        }
                        types.push(FuncType { params, results });
                    }
                }
                2 => {
                    // Import section
                    let count = checked_count(sr.read_u32_leb()?, sr.remaining(), 4, 4096, "import")?;
                    for _ in 0..count {
                        let module = sr.read_name()?;
                        let name = sr.read_name()?;
                        let kind = sr.read_u8()?;
                        if kind != 0x00 {
                            return Err(WasmError::SandboxViolation(format!(
                                "E-Y4010: forbidden non-function import `{module}::{name}`"
                            )));
                        }
                        let type_idx = sr.read_u32_leb()?;
                        let sig = types
                            .get(type_idx as usize)
                            .ok_or_else(|| WasmError::InvalidBinary("import references invalid type index".into()))?;
                        let host = HostFn::from_import(&module, &name, sig)?;
                        imports.push((type_idx, host));
                    }
                }
                3 => {
                    // Function section
                    let count = checked_count(sr.read_u32_leb()?, sr.remaining(), 1, 65_536, "function")?;
                    for _ in 0..count {
                        func_type_idxs.push(sr.read_u32_leb()?);
                    }
                }
                4 => {
                    // Table section: skip
                }
                5 => {
                    // Memory section
                    let count = sr.read_u32_leb()? as usize;
                    if count > 1 {
                        return Err(WasmError::InvalidBinary("multiple memories not supported".into()));
                    }
                    if count == 1 {
                        let flags = sr.read_u8()?;
                        let min_p = sr.read_u32_leb()?;
                        let max_p = if (flags & 0x01) != 0 {
                            sr.read_u32_leb()?.min(MAX_MEMORY_PAGES)
                        } else {
                            MAX_MEMORY_PAGES
                        };
                        if min_p > MAX_MEMORY_PAGES {
                            return Err(WasmError::Trap(format!(
                                "initial memory {min_p} pages exceeds {MAX_MEMORY_PAGES} page cap"
                            )));
                        }
                        mem_min_pages = min_p;
                        mem_max_pages = max_p.max(min_p);
                        has_memory = true;
                    }
                }
                6 => {
                    // Global section
                    let count = checked_count(sr.read_u32_leb()?, sr.remaining(), 4, 65_536, "global")?;
                    for _ in 0..count {
                        let ty = parse_valtype(sr.read_u8()?)?;
                        let mutable = sr.read_u8()? != 0;
                        let init = eval_const_expr(&mut sr, ty)?;
                        globals.push(GlobalDecl { ty, mutable, init });
                    }
                }
                7 => {
                    // Export section
                    let count = checked_count(sr.read_u32_leb()?, sr.remaining(), 3, 65_536, "export")?;
                    for _ in 0..count {
                        let name = sr.read_name()?;
                        let kind = sr.read_u8()?;
                        let idx = sr.read_u32_leb()?;
                        if kind == 0x00 {
                            exports.insert(name, idx);
                        }
                    }
                }
                8 => {
                    // Start section
                    start_func = Some(sr.read_u32_leb()?);
                }
                9 | 12 => {
                    // Element / DataCount section: skip
                }
                10 => {
                    // Code section
                    let count = sr.read_u32_leb()? as usize;
                    if count != func_type_idxs.len() {
                        return Err(WasmError::InvalidBinary("code count != function count".into()));
                    }
                    for &type_idx in &func_type_idxs {
                        if (type_idx as usize) >= types.len() {
                            return Err(WasmError::InvalidBinary("invalid func type index".into()));
                        }
                        let body_len = sr.read_u32_leb()? as usize;
                        let body_bytes = sr.read_bytes(body_len)?;
                        let mut br = Reader::new(body_bytes);
                        let local_groups = checked_count(br.read_u32_leb()?, br.remaining(), 2, 4096, "local groups")?;
                        let mut locals = Vec::new();
                        for _ in 0..local_groups {
                            let n = br.read_u32_leb()? as usize;
                            let ty = parse_valtype(br.read_u8()?)?;
                            if locals.len().saturating_add(n) > 4096 {
                                return Err(WasmError::InvalidBinary("too many locals".into()));
                            }
                            locals.extend(std::iter::repeat_n(ty, n));
                        }
                        let code = parse_expr(&mut br)?;
                        funcs.push(FuncBody { type_idx, locals, code });
                    }
                }
                11 => {
                    // Data section
                    let count = checked_count(sr.read_u32_leb()?, sr.remaining(), 4, 65_536, "data")?;
                    for _ in 0..count {
                        let mode = sr.read_u32_leb()?;
                        if mode != 0 {
                            return Err(WasmError::InvalidBinary("only active memory 0 data segments supported".into()));
                        }
                        let offset = match eval_const_expr(&mut sr, ValType::I32)? {
                            Val::I32(v) => v as u32,
                            _ => 0,
                        };
                        let len = sr.read_u32_leb()? as usize;
                        let seg_bytes = sr.read_bytes(len)?.to_vec();
                        data.push(DataSegment { offset, bytes: seg_bytes });
                    }
                }
                other => {
                    return Err(WasmError::InvalidBinary(format!("unknown section id {other}")));
                }
            }
        }
        if !has_memory {
            mem_min_pages = 1;
            mem_max_pages = MAX_MEMORY_PAGES;
        }
        Ok(Self {
            types,
            imports,
            funcs,
            mem_min_pages,
            mem_max_pages,
            globals,
            exports,
            data,
            start_func,
        })
    }

    fn func_type(&self, func_idx: u32) -> Result<&FuncType, WasmError> {
        let i = func_idx as usize;
        let type_idx = if i < self.imports.len() {
            self.imports[i].0
        } else {
            let fi = i - self.imports.len();
            self.funcs
                .get(fi)
                .ok_or_else(|| WasmError::Trap("invalid function index".into()))?
                .type_idx
        };
        self.types
            .get(type_idx as usize)
            .ok_or_else(|| WasmError::InvalidBinary("invalid type index".into()))
    }
}

pub struct WasmHostCtx<'a> {
    pub pins: &'a BTreeMap<String, f64>,
    pub params: &'a BTreeMap<String, f64>,
    pub controls: &'a BTreeMap<String, f64>,
    pub state: &'a mut BTreeMap<String, f64>,
    pub pin_outputs: &'a mut BTreeMap<String, f64>,
    pub t_ms: f64,
}

#[derive(Debug, Clone)]
pub struct WasmInstance {
    module: Arc<WasmModule>,
    memory: Vec<u8>,
    globals: Vec<Val>,
}

impl WasmInstance {
    pub fn instantiate(module: Arc<WasmModule>) -> Result<Self, WasmError> {
        let mem_bytes = (module.mem_min_pages as usize) * PAGE_SIZE;
        let mut memory = vec![0u8; mem_bytes];
        for seg in &module.data {
            let start = seg.offset as usize;
            let end = start.checked_add(seg.bytes.len()).ok_or_else(|| {
                WasmError::Trap("out of bounds data segment".into())
            })?;
            if end > memory.len() {
                return Err(WasmError::Trap("out of bounds data segment".into()));
            }
            memory[start..end].copy_from_slice(&seg.bytes);
        }
        let globals = module.globals.iter().map(|g| g.init).collect();
        let mut inst = Self { module, memory, globals };

        if let Some(start_idx) = inst.module.start_func {
            let mut empty_state = BTreeMap::new();
            let mut empty_outs = BTreeMap::new();
            let empty_map = BTreeMap::new();
            let mut host = WasmHostCtx {
                pins: &empty_map,
                params: &empty_map,
                controls: &empty_map,
                state: &mut empty_state,
                pin_outputs: &mut empty_outs,
                t_ms: 0.0,
            };
            let mut fuel = DEFAULT_FUEL;
            inst.call_func(start_idx, &[], &mut host, &mut fuel)?;
        }

        if let Some(&ver_idx) = inst.module.exports.get("zs_abi_version") {
            let sig = inst.module.func_type(ver_idx)?.clone();
            if !sig.params.is_empty() || sig.results != [ValType::I32] {
                return Err(WasmError::SandboxViolation(
                    "E-Y4011: zs_abi_version must have signature () -> i32".into(),
                ));
            }
            let mut empty_state = BTreeMap::new();
            let mut empty_outs = BTreeMap::new();
            let empty_map = BTreeMap::new();
            let mut host = WasmHostCtx {
                pins: &empty_map,
                params: &empty_map,
                controls: &empty_map,
                state: &mut empty_state,
                pin_outputs: &mut empty_outs,
                t_ms: 0.0,
            };
            let mut fuel = DEFAULT_FUEL;
            let res = inst.call_func(ver_idx, &[], &mut host, &mut fuel)?;
            let ver = res.first().copied().ok_or_else(|| {
                WasmError::SandboxViolation("E-Y4011: zs_abi_version returned no value".into())
            })?.as_i32()?;
            if ver != 1 {
                return Err(WasmError::SandboxViolation(format!(
                    "E-Y4011: unsupported plugin ABI version {ver} (expected 1)"
                )));
            }
        }

        Ok(inst)
    }

    pub fn step(
        &mut self,
        t_ms: f64,
        pins: &BTreeMap<String, f64>,
        params: &BTreeMap<String, f64>,
        controls: &BTreeMap<String, f64>,
        state: &mut BTreeMap<String, f64>,
        pin_outputs: &mut BTreeMap<String, f64>,
    ) -> Result<(), WasmError> {
        self.step_with_fuel(t_ms, DEFAULT_FUEL, pins, params, controls, state, pin_outputs)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_with_fuel(
        &mut self,
        t_ms: f64,
        mut fuel: u64,
        pins: &BTreeMap<String, f64>,
        params: &BTreeMap<String, f64>,
        controls: &BTreeMap<String, f64>,
        state: &mut BTreeMap<String, f64>,
        pin_outputs: &mut BTreeMap<String, f64>,
    ) -> Result<(), WasmError> {
        let Some(&step_idx) = self.module.exports.get("zs_step") else {
            return Err(WasmError::Trap("missing exported function `zs_step`".into()));
        };
        let sig = self.module.func_type(step_idx)?.clone();
        let args = match sig.params.as_slice() {
            [ValType::F64] => vec![Val::F64(t_ms)],
            [] => Vec::new(),
            _ => {
                return Err(WasmError::SandboxViolation(
                    "E-Y4011: zs_step must take (f64) or ()".into(),
                ));
            }
        };
        let mut host = WasmHostCtx { pins, params, controls, state, pin_outputs, t_ms };
        self.call_func(step_idx, &args, &mut host, &mut fuel)?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn call_exported(
        &mut self,
        name: &str,
        args: &[Val],
        fuel: &mut u64,
        host: &mut WasmHostCtx<'_>,
    ) -> Result<Vec<Val>, WasmError> {
        let Some(&idx) = self.module.exports.get(name) else {
            return Err(WasmError::Trap(format!("export `{name}` not found")));
        };
        self.call_func(idx, args, host, fuel)
    }

    fn read_str(&self, ptr: i32, len: i32) -> Result<String, WasmError> {
        if ptr < 0 || len < 0 {
            return Err(WasmError::Trap("out of bounds memory access".into()));
        }
        let start = ptr as usize;
        let end = start.checked_add(len as usize).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        let slice = self.memory.get(start..end).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        Ok(String::from_utf8_lossy(slice).into_owned())
    }

    fn mem_read<const N: usize>(&self, base: i32, offset: u32) -> Result<[u8; N], WasmError> {
        let ea = (base as u32 as usize).checked_add(offset as usize).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        let end = ea.checked_add(N).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        let slice = self.memory.get(ea..end).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        let mut buf = [0u8; N];
        buf.copy_from_slice(slice);
        Ok(buf)
    }

    fn mem_write(&mut self, base: i32, offset: u32, bytes: &[u8]) -> Result<(), WasmError> {
        let ea = (base as u32 as usize).checked_add(offset as usize).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        let end = ea.checked_add(bytes.len()).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        let slice = self.memory.get_mut(ea..end).ok_or_else(|| {
            WasmError::Trap("out of bounds memory access".into())
        })?;
        slice.copy_from_slice(bytes);
        Ok(())
    }

    fn call_func(
        &mut self,
        entry_idx: u32,
        entry_args: &[Val],
        host: &mut WasmHostCtx<'_>,
        fuel: &mut u64,
    ) -> Result<Vec<Val>, WasmError> {
        let module = self.module.clone();
        let imports_len = module.imports.len();
        let entry_fi = entry_idx as usize;
        if entry_fi < imports_len {
            let host_fn = module.imports[entry_fi].1;
            return self.invoke_host(host_fn, entry_args, host);
        }

        #[derive(Debug, Clone)]
        struct Label {
            is_loop: bool,
            start_pc: usize,
            end_pc: usize,
            stack_height: usize,
            arity: usize,
        }

        struct CallFrame {
            body_idx: usize,
            locals: Vec<Val>,
            stack: Vec<Val>,
            labels: Vec<Label>,
            pc: usize,
            result_arity: usize,
        }

        let make_frame = |func_idx: u32, args: &[Val]| -> Result<CallFrame, WasmError> {
            let fi = func_idx as usize;
            let body_idx = fi
                .checked_sub(imports_len)
                .ok_or_else(|| WasmError::Trap("invalid function index".into()))?;
            let body = module
                .funcs
                .get(body_idx)
                .ok_or_else(|| WasmError::Trap("invalid function index".into()))?;
            let sig = &module.types[body.type_idx as usize];
            if args.len() != sig.params.len() {
                return Err(WasmError::Trap("argument count mismatch".into()));
            }
            let mut locals = Vec::with_capacity(args.len() + body.locals.len());
            locals.extend_from_slice(args);
            for &lt in &body.locals {
                locals.push(Val::default_for(lt));
            }
            Ok(CallFrame {
                body_idx,
                locals,
                stack: Vec::new(),
                labels: Vec::new(),
                pc: 0,
                result_arity: sig.results.len(),
            })
        };

        let branch_to = |depth_lbl: u32,
                         labels: &mut Vec<Label>,
                         stack: &mut Vec<Val>,
                         pc: &mut usize|
         -> Result<bool, WasmError> {
            let d = depth_lbl as usize;
            if d > labels.len() {
                return Err(WasmError::Trap("invalid branch depth".into()));
            }
            if d == labels.len() {
                return Ok(true); // branch out of function == return
            }
            let target_idx = labels.len() - 1 - d;
            let target = labels[target_idx].clone();
            let keep = if target.is_loop { 0 } else { target.arity };
            let mut vals = Vec::with_capacity(keep);
            for _ in 0..keep {
                vals.push(stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?);
            }
            vals.reverse();
            stack.truncate(target.stack_height);
            stack.extend(vals);
            if target.is_loop {
                labels.truncate(target_idx + 1);
                *pc = target.start_pc;
            } else {
                labels.truncate(target_idx);
                *pc = target.end_pc;
            }
            Ok(false)
        };

        let mut frames = vec![make_frame(entry_idx, entry_args)?];

        loop {
            let mut returning = false;
            let mut next_frame_to_push = None;
            let current_depth = frames.len();
            {
                let frame = frames.last_mut().ok_or_else(|| WasmError::Trap("empty call stack".into()))?;
                let code = &module.funcs[frame.body_idx].code;
                if frame.pc >= code.len() {
                    returning = true;
                } else {
                    if *fuel == 0 {
                        return Err(WasmError::Trap("fuel exhausted".into()));
                    }
                    *fuel -= 1;

                    let pc = frame.pc;
                    let stack = &mut frame.stack;
                    let labels = &mut frame.labels;
                    let locals = &mut frame.locals;

                    match &code[pc] {
                        Instr::Unreachable => return Err(WasmError::Trap("unreachable executed".into())),
                        Instr::Nop => frame.pc += 1,
                        Instr::Block { ty, end_pc } => {
                            labels.push(Label {
                                is_loop: false,
                                start_pc: pc + 1,
                                end_pc: *end_pc + 1,
                                stack_height: stack.len(),
                                arity: ty.arity(),
                            });
                            frame.pc += 1;
                        }
                        Instr::Loop { ty, end_pc } => {
                            labels.push(Label {
                                is_loop: true,
                                start_pc: pc + 1,
                                end_pc: *end_pc + 1,
                                stack_height: stack.len(),
                                arity: ty.arity(),
                            });
                            frame.pc += 1;
                        }
                        Instr::If { ty, else_pc, end_pc } => {
                            let cond = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            labels.push(Label {
                                is_loop: false,
                                start_pc: pc + 1,
                                end_pc: *end_pc + 1,
                                stack_height: stack.len(),
                                arity: ty.arity(),
                            });
                            if cond != 0 {
                                frame.pc += 1;
                            } else if let Some(epc) = else_pc {
                                frame.pc = *epc + 1;
                            } else {
                                labels.pop();
                                frame.pc = *end_pc + 1;
                            }
                        }
                        Instr::Else { end_pc } => {
                            labels.pop();
                            frame.pc = *end_pc + 1;
                        }
                        Instr::End => {
                            if labels.pop().is_none() {
                                returning = true;
                            } else {
                                frame.pc += 1;
                            }
                        }
                        Instr::Br(d) => {
                            if branch_to(*d, labels, stack, &mut frame.pc)? {
                                returning = true;
                            }
                        }
                        Instr::BrIf(d) => {
                            let cond = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            if cond != 0 {
                                if branch_to(*d, labels, stack, &mut frame.pc)? {
                                    returning = true;
                                }
                            } else {
                                frame.pc += 1;
                            }
                        }
                        Instr::BrTable(targets, default_lbl) => {
                            let idx = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()? as u32 as usize;
                            let lbl = targets.get(idx).copied().unwrap_or(*default_lbl);
                            if branch_to(lbl, labels, stack, &mut frame.pc)? {
                                returning = true;
                            }
                        }
                        Instr::Return => {
                            returning = true;
                        }
                        Instr::Call(callee) => {
                            let callee = *callee;
                            let csig = module.func_type(callee)?;
                            let n = csig.params.len();
                            if stack.len() < n {
                                return Err(WasmError::Trap("stack underflow on call".into()));
                            }
                            let cargs = stack.split_off(stack.len() - n);
                            let cfi = callee as usize;
                            if cfi < imports_len {
                                let host_fn = module.imports[cfi].1;
                                let res = self.invoke_host(host_fn, &cargs, host)?;
                                frame.stack.extend(res);
                                frame.pc += 1;
                            } else {
                                if current_depth >= MAX_CALL_DEPTH {
                                    return Err(WasmError::Trap("call stack exhausted".into()));
                                }
                                frame.pc += 1;
                                next_frame_to_push = Some(make_frame(callee, &cargs)?);
                            }
                        }
                        Instr::Drop => {
                            stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?;
                            frame.pc += 1;
                        }
                        Instr::Select => {
                            let c = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let v2 = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?;
                            let v1 = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?;
                            stack.push(if c != 0 { v1 } else { v2 });
                            frame.pc += 1;
                        }
                        Instr::LocalGet(i) => {
                            let v = *locals.get(*i as usize).ok_or_else(|| WasmError::Trap("invalid local".into()))?;
                            stack.push(v);
                            frame.pc += 1;
                        }
                        Instr::LocalSet(i) => {
                            let v = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?;
                            let slot = locals.get_mut(*i as usize).ok_or_else(|| WasmError::Trap("invalid local".into()))?;
                            *slot = v;
                            frame.pc += 1;
                        }
                        Instr::LocalTee(i) => {
                            let v = *stack.last().ok_or_else(|| WasmError::Trap("stack underflow".into()))?;
                            let slot = locals.get_mut(*i as usize).ok_or_else(|| WasmError::Trap("invalid local".into()))?;
                            *slot = v;
                            frame.pc += 1;
                        }
                        Instr::GlobalGet(i) => {
                            let v = *self.globals.get(*i as usize).ok_or_else(|| WasmError::Trap("invalid global".into()))?;
                            stack.push(v);
                            frame.pc += 1;
                        }
                        Instr::GlobalSet(i) => {
                            let v = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?;
                            if !module.globals.get(*i as usize).is_some_and(|g| g.mutable) {
                                return Err(WasmError::Trap("immutable global".into()));
                            }
                            self.globals[*i as usize] = v;
                            frame.pc += 1;
                        }
                        Instr::I32Load(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<4>(base, *off)?;
                            frame.stack.push(Val::I32(i32::from_le_bytes(b)));
                            frame.pc += 1;
                        }
                        Instr::I64Load(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<8>(base, *off)?;
                            frame.stack.push(Val::I64(i64::from_le_bytes(b)));
                            frame.pc += 1;
                        }
                        Instr::F32Load(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<4>(base, *off)?;
                            frame.stack.push(Val::F32(f32::from_le_bytes(b)));
                            frame.pc += 1;
                        }
                        Instr::F64Load(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<8>(base, *off)?;
                            frame.stack.push(Val::F64(f64::from_le_bytes(b)));
                            frame.pc += 1;
                        }
                        Instr::I32Load8S(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<1>(base, *off)?;
                            frame.stack.push(Val::I32((b[0] as i8) as i32));
                            frame.pc += 1;
                        }
                        Instr::I32Load8U(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<1>(base, *off)?;
                            frame.stack.push(Val::I32(b[0] as i32));
                            frame.pc += 1;
                        }
                        Instr::I32Load16S(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<2>(base, *off)?;
                            frame.stack.push(Val::I32(i16::from_le_bytes(b) as i32));
                            frame.pc += 1;
                        }
                        Instr::I32Load16U(off) => {
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let b = self.mem_read::<2>(base, *off)?;
                            frame.stack.push(Val::I32(u16::from_le_bytes(b) as i32));
                            frame.pc += 1;
                        }
                        Instr::I32Store(off) => {
                            let val = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let off = *off;
                            self.mem_write(base, off, &val.to_le_bytes())?;
                            frame.pc += 1;
                        }
                        Instr::I64Store(off) => {
                            let val = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i64()?;
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let off = *off;
                            self.mem_write(base, off, &val.to_le_bytes())?;
                            frame.pc += 1;
                        }
                        Instr::F32Store(off) => {
                            let val = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_f32()?;
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let off = *off;
                            self.mem_write(base, off, &val.to_le_bytes())?;
                            frame.pc += 1;
                        }
                        Instr::F64Store(off) => {
                            let val = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_f64()?;
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let off = *off;
                            self.mem_write(base, off, &val.to_le_bytes())?;
                            frame.pc += 1;
                        }
                        Instr::I32Store8(off) => {
                            let val = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let off = *off;
                            self.mem_write(base, off, &[val as u8])?;
                            frame.pc += 1;
                        }
                        Instr::I32Store16(off) => {
                            let val = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let base = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()?;
                            let off = *off;
                            self.mem_write(base, off, &(val as u16).to_le_bytes())?;
                            frame.pc += 1;
                        }
                        Instr::MemorySize => {
                            stack.push(Val::I32((self.memory.len() / PAGE_SIZE) as i32));
                            frame.pc += 1;
                        }
                        Instr::MemoryGrow => {
                            let delta = stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()? as u32;
                            let cur_pages = (self.memory.len() / PAGE_SIZE) as u32;
                            let max_pages = module.mem_max_pages.min(MAX_MEMORY_PAGES);
                            if let Some(new_pages) = cur_pages.checked_add(delta) {
                                if new_pages <= max_pages {
                                    self.memory.resize((new_pages as usize) * PAGE_SIZE, 0);
                                    frame.stack.push(Val::I32(cur_pages as i32));
                                } else {
                                    frame.stack.push(Val::I32(-1));
                                }
                            } else {
                                frame.stack.push(Val::I32(-1));
                            }
                            frame.pc += 1;
                        }
                        Instr::I32Const(v) => { stack.push(Val::I32(*v)); frame.pc += 1; }
                        Instr::I64Const(v) => { stack.push(Val::I64(*v)); frame.pc += 1; }
                        Instr::F32Const(v) => { stack.push(Val::F32(*v)); frame.pc += 1; }
                        Instr::F64Const(v) => { stack.push(Val::F64(*v)); frame.pc += 1; }

                        Instr::I32Eqz => {
                            let a = pop_i32(stack)?;
                            stack.push(Val::I32(i32::from(a == 0)));
                            frame.pc += 1;
                        }
                        Instr::I32Eq => { bin_i32(stack, |a, b| i32::from(a == b))?; frame.pc += 1; }
                        Instr::I32Ne => { bin_i32(stack, |a, b| i32::from(a != b))?; frame.pc += 1; }
                        Instr::I32LtS => { bin_i32(stack, |a, b| i32::from(a < b))?; frame.pc += 1; }
                        Instr::I32LtU => { bin_i32(stack, |a, b| i32::from((a as u32) < (b as u32)))?; frame.pc += 1; }
                        Instr::I32GtS => { bin_i32(stack, |a, b| i32::from(a > b))?; frame.pc += 1; }
                        Instr::I32GtU => { bin_i32(stack, |a, b| i32::from((a as u32) > (b as u32)))?; frame.pc += 1; }
                        Instr::I32LeS => { bin_i32(stack, |a, b| i32::from(a <= b))?; frame.pc += 1; }
                        Instr::I32LeU => { bin_i32(stack, |a, b| i32::from((a as u32) <= (b as u32)))?; frame.pc += 1; }
                        Instr::I32GeS => { bin_i32(stack, |a, b| i32::from(a >= b))?; frame.pc += 1; }
                        Instr::I32GeU => { bin_i32(stack, |a, b| i32::from((a as u32) >= (b as u32)))?; frame.pc += 1; }

                        Instr::I64Eqz => {
                            let a = pop_i64(stack)?;
                            stack.push(Val::I32(i32::from(a == 0)));
                            frame.pc += 1;
                        }
                        Instr::I64Eq => { cmp_i64(stack, |a, b| a == b)?; frame.pc += 1; }
                        Instr::I64Ne => { cmp_i64(stack, |a, b| a != b)?; frame.pc += 1; }
                        Instr::I64LtS => { cmp_i64(stack, |a, b| a < b)?; frame.pc += 1; }
                        Instr::I64LtU => { cmp_i64(stack, |a, b| (a as u64) < (b as u64))?; frame.pc += 1; }
                        Instr::I64GtS => { cmp_i64(stack, |a, b| a > b)?; frame.pc += 1; }
                        Instr::I64GtU => { cmp_i64(stack, |a, b| (a as u64) > (b as u64))?; frame.pc += 1; }
                        Instr::I64LeS => { cmp_i64(stack, |a, b| a <= b)?; frame.pc += 1; }
                        Instr::I64LeU => { cmp_i64(stack, |a, b| (a as u64) <= (b as u64))?; frame.pc += 1; }
                        Instr::I64GeS => { cmp_i64(stack, |a, b| a >= b)?; frame.pc += 1; }
                        Instr::I64GeU => { cmp_i64(stack, |a, b| (a as u64) >= (b as u64))?; frame.pc += 1; }

                        Instr::F32Eq => { cmp_f32(stack, |a, b| a == b)?; frame.pc += 1; }
                        Instr::F32Ne => { cmp_f32(stack, |a, b| a != b)?; frame.pc += 1; }
                        Instr::F32Lt => { cmp_f32(stack, |a, b| a < b)?; frame.pc += 1; }
                        Instr::F32Gt => { cmp_f32(stack, |a, b| a > b)?; frame.pc += 1; }
                        Instr::F32Le => { cmp_f32(stack, |a, b| a <= b)?; frame.pc += 1; }
                        Instr::F32Ge => { cmp_f32(stack, |a, b| a >= b)?; frame.pc += 1; }

                        Instr::F64Eq => { cmp_f64(stack, |a, b| a == b)?; frame.pc += 1; }
                        Instr::F64Ne => { cmp_f64(stack, |a, b| a != b)?; frame.pc += 1; }
                        Instr::F64Lt => { cmp_f64(stack, |a, b| a < b)?; frame.pc += 1; }
                        Instr::F64Gt => { cmp_f64(stack, |a, b| a > b)?; frame.pc += 1; }
                        Instr::F64Le => { cmp_f64(stack, |a, b| a <= b)?; frame.pc += 1; }
                        Instr::F64Ge => { cmp_f64(stack, |a, b| a >= b)?; frame.pc += 1; }

                        Instr::I32Clz => { let a = pop_i32(stack)?; stack.push(Val::I32(a.leading_zeros() as i32)); frame.pc += 1; }
                        Instr::I32Ctz => { let a = pop_i32(stack)?; stack.push(Val::I32(a.trailing_zeros() as i32)); frame.pc += 1; }
                        Instr::I32Popcnt => { let a = pop_i32(stack)?; stack.push(Val::I32(a.count_ones() as i32)); frame.pc += 1; }
                        Instr::I32Add => { bin_i32(stack, |a, b| a.wrapping_add(b))?; frame.pc += 1; }
                        Instr::I32Sub => { bin_i32(stack, |a, b| a.wrapping_sub(b))?; frame.pc += 1; }
                        Instr::I32Mul => { bin_i32(stack, |a, b| a.wrapping_mul(b))?; frame.pc += 1; }
                        Instr::I32DivS => {
                            let b = pop_i32(stack)?;
                            let a = pop_i32(stack)?;
                            if b == 0 {
                                return Err(WasmError::Trap("integer divide by zero".into()));
                            }
                            let q = a.checked_div(b).ok_or_else(|| WasmError::Trap("integer overflow".into()))?;
                            stack.push(Val::I32(q));
                            frame.pc += 1;
                        }
                        Instr::I32DivU => {
                            let b = pop_i32(stack)? as u32;
                            let a = pop_i32(stack)? as u32;
                            if b == 0 {
                                return Err(WasmError::Trap("integer divide by zero".into()));
                            }
                            stack.push(Val::I32((a / b) as i32));
                            frame.pc += 1;
                        }
                        Instr::I32RemS => {
                            let b = pop_i32(stack)?;
                            let a = pop_i32(stack)?;
                            if b == 0 {
                                return Err(WasmError::Trap("integer divide by zero".into()));
                            }
                            let rem = if a == i32::MIN && b == -1 { 0 } else { a.wrapping_rem(b) };
                            stack.push(Val::I32(rem));
                            frame.pc += 1;
                        }
                        Instr::I32RemU => {
                            let b = pop_i32(stack)? as u32;
                            let a = pop_i32(stack)? as u32;
                            if b == 0 {
                                return Err(WasmError::Trap("integer divide by zero".into()));
                            }
                            stack.push(Val::I32((a % b) as i32));
                            frame.pc += 1;
                        }
                        Instr::I32And => { bin_i32(stack, |a, b| a & b)?; frame.pc += 1; }
                        Instr::I32Or => { bin_i32(stack, |a, b| a | b)?; frame.pc += 1; }
                        Instr::I32Xor => { bin_i32(stack, |a, b| a ^ b)?; frame.pc += 1; }
                        Instr::I32Shl => { bin_i32(stack, |a, b| a.wrapping_shl(b as u32))?; frame.pc += 1; }
                        Instr::I32ShrS => { bin_i32(stack, |a, b| a.wrapping_shr(b as u32))?; frame.pc += 1; }
                        Instr::I32ShrU => { bin_i32(stack, |a, b| ((a as u32).wrapping_shr(b as u32)) as i32)?; frame.pc += 1; }
                        Instr::I32Rotl => { bin_i32(stack, |a, b| (a as u32).rotate_left(b as u32) as i32)?; frame.pc += 1; }
                        Instr::I32Rotr => { bin_i32(stack, |a, b| (a as u32).rotate_right(b as u32) as i32)?; frame.pc += 1; }

                        Instr::I64Add => { bin_i64(stack, |a, b| a.wrapping_add(b))?; frame.pc += 1; }
                        Instr::I64Sub => { bin_i64(stack, |a, b| a.wrapping_sub(b))?; frame.pc += 1; }
                        Instr::I64Mul => { bin_i64(stack, |a, b| a.wrapping_mul(b))?; frame.pc += 1; }
                        Instr::I64DivS => {
                            let b = pop_i64(stack)?;
                            let a = pop_i64(stack)?;
                            if b == 0 { return Err(WasmError::Trap("integer divide by zero".into())); }
                            let q = a.checked_div(b).ok_or_else(|| WasmError::Trap("integer overflow".into()))?;
                            stack.push(Val::I64(q));
                            frame.pc += 1;
                        }
                        Instr::I64DivU => {
                            let b = pop_i64(stack)? as u64;
                            let a = pop_i64(stack)? as u64;
                            if b == 0 { return Err(WasmError::Trap("integer divide by zero".into())); }
                            stack.push(Val::I64((a / b) as i64));
                            frame.pc += 1;
                        }
                        Instr::I64RemS => {
                            let b = pop_i64(stack)?;
                            let a = pop_i64(stack)?;
                            if b == 0 { return Err(WasmError::Trap("integer divide by zero".into())); }
                            let r = if a == i64::MIN && b == -1 { 0 } else { a.wrapping_rem(b) };
                            stack.push(Val::I64(r));
                            frame.pc += 1;
                        }
                        Instr::I64RemU => {
                            let b = pop_i64(stack)? as u64;
                            let a = pop_i64(stack)? as u64;
                            if b == 0 { return Err(WasmError::Trap("integer divide by zero".into())); }
                            stack.push(Val::I64((a % b) as i64));
                            frame.pc += 1;
                        }
                        Instr::I64And => { bin_i64(stack, |a, b| a & b)?; frame.pc += 1; }
                        Instr::I64Or => { bin_i64(stack, |a, b| a | b)?; frame.pc += 1; }
                        Instr::I64Xor => { bin_i64(stack, |a, b| a ^ b)?; frame.pc += 1; }
                        Instr::I64Shl => { bin_i64(stack, |a, b| a.wrapping_shl(b as u32))?; frame.pc += 1; }
                        Instr::I64ShrS => { bin_i64(stack, |a, b| a.wrapping_shr(b as u32))?; frame.pc += 1; }
                        Instr::I64ShrU => { bin_i64(stack, |a, b| ((a as u64).wrapping_shr(b as u32)) as i64)?; frame.pc += 1; }
                        Instr::I64Rotl => { bin_i64(stack, |a, b| (a as u64).rotate_left(b as u32) as i64)?; frame.pc += 1; }
                        Instr::I64Rotr => { bin_i64(stack, |a, b| (a as u64).rotate_right(b as u32) as i64)?; frame.pc += 1; }

                        Instr::F32Abs => { un_f32(stack, f32::abs)?; frame.pc += 1; }
                        Instr::F32Neg => { un_f32(stack, |a| -a)?; frame.pc += 1; }
                        Instr::F32Ceil => { un_f32(stack, f32::ceil)?; frame.pc += 1; }
                        Instr::F32Floor => { un_f32(stack, f32::floor)?; frame.pc += 1; }
                        Instr::F32Trunc => { un_f32(stack, f32::trunc)?; frame.pc += 1; }
                        Instr::F32Nearest => { un_f32(stack, f32::round_ties_even)?; frame.pc += 1; }
                        Instr::F32Sqrt => { un_f32(stack, f32::sqrt)?; frame.pc += 1; }
                        Instr::F32Add => { bin_f32(stack, |a, b| a + b)?; frame.pc += 1; }
                        Instr::F32Sub => { bin_f32(stack, |a, b| a - b)?; frame.pc += 1; }
                        Instr::F32Mul => { bin_f32(stack, |a, b| a * b)?; frame.pc += 1; }
                        Instr::F32Div => { bin_f32(stack, |a, b| a / b)?; frame.pc += 1; }
                        Instr::F32Min => { bin_f32(stack, f32::min)?; frame.pc += 1; }
                        Instr::F32Max => { bin_f32(stack, f32::max)?; frame.pc += 1; }
                        Instr::F32Copysign => { bin_f32(stack, f32::copysign)?; frame.pc += 1; }

                        Instr::F64Abs => { un_f64(stack, f64::abs)?; frame.pc += 1; }
                        Instr::F64Neg => { un_f64(stack, |a| -a)?; frame.pc += 1; }
                        Instr::F64Ceil => { un_f64(stack, f64::ceil)?; frame.pc += 1; }
                        Instr::F64Floor => { un_f64(stack, f64::floor)?; frame.pc += 1; }
                        Instr::F64Trunc => { un_f64(stack, f64::trunc)?; frame.pc += 1; }
                        Instr::F64Nearest => { un_f64(stack, f64::round_ties_even)?; frame.pc += 1; }
                        Instr::F64Sqrt => { un_f64(stack, f64::sqrt)?; frame.pc += 1; }
                        Instr::F64Add => { bin_f64(stack, |a, b| a + b)?; frame.pc += 1; }
                        Instr::F64Sub => { bin_f64(stack, |a, b| a - b)?; frame.pc += 1; }
                        Instr::F64Mul => { bin_f64(stack, |a, b| a * b)?; frame.pc += 1; }
                        Instr::F64Div => { bin_f64(stack, |a, b| a / b)?; frame.pc += 1; }
                        Instr::F64Min => { bin_f64(stack, f64::min)?; frame.pc += 1; }
                        Instr::F64Max => { bin_f64(stack, f64::max)?; frame.pc += 1; }
                        Instr::F64Copysign => { bin_f64(stack, f64::copysign)?; frame.pc += 1; }

                        Instr::I32WrapI64 => {
                            let v = pop_i64(stack)?;
                            stack.push(Val::I32(v as i32));
                            frame.pc += 1;
                        }
                        Instr::I32TruncF32S => {
                            let v = pop_f32(stack)?.trunc();
                            if v.is_nan() || v < -2147483648.0 || v >= 2147483648.0 {
                                return Err(WasmError::Trap("invalid conversion to integer".into()));
                            }
                            stack.push(Val::I32(v as i32));
                            frame.pc += 1;
                        }
                        Instr::I32TruncF32U => {
                            let v = pop_f32(stack)?.trunc();
                            if v.is_nan() || v <= -1.0 || v >= 4294967296.0 {
                                return Err(WasmError::Trap("invalid conversion to integer".into()));
                            }
                            stack.push(Val::I32((v as u32) as i32));
                            frame.pc += 1;
                        }
                        Instr::I32TruncF64S => {
                            let v = pop_f64(stack)?.trunc();
                            if v.is_nan() || v < -2147483648.0 || v >= 2147483648.0 {
                                return Err(WasmError::Trap("invalid conversion to integer".into()));
                            }
                            stack.push(Val::I32(v as i32));
                            frame.pc += 1;
                        }
                        Instr::I32TruncF64U => {
                            let v = pop_f64(stack)?.trunc();
                            if v.is_nan() || v <= -1.0 || v >= 4294967296.0 {
                                return Err(WasmError::Trap("invalid conversion to integer".into()));
                            }
                            stack.push(Val::I32((v as u32) as i32));
                            frame.pc += 1;
                        }
                        Instr::I64ExtendI32S => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::I64(v as i64));
                            frame.pc += 1;
                        }
                        Instr::I64ExtendI32U => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::I64((v as u32) as i64));
                            frame.pc += 1;
                        }
                        Instr::F32ConvertI32S => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::F32(v as f32));
                            frame.pc += 1;
                        }
                        Instr::F32ConvertI32U => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::F32((v as u32) as f32));
                            frame.pc += 1;
                        }
                        Instr::F32DemoteF64 => {
                            let v = pop_f64(stack)?;
                            stack.push(Val::F32(v as f32));
                            frame.pc += 1;
                        }
                        Instr::F64ConvertI32S => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::F64(v as f64));
                            frame.pc += 1;
                        }
                        Instr::F64ConvertI32U => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::F64((v as u32) as f64));
                            frame.pc += 1;
                        }
                        Instr::F64ConvertI64S => {
                            let v = pop_i64(stack)?;
                            stack.push(Val::F64(v as f64));
                            frame.pc += 1;
                        }
                        Instr::F64ConvertI64U => {
                            let v = pop_i64(stack)?;
                            stack.push(Val::F64((v as u64) as f64));
                            frame.pc += 1;
                        }
                        Instr::F64PromoteF32 => {
                            let v = pop_f32(stack)?;
                            stack.push(Val::F64(v as f64));
                            frame.pc += 1;
                        }
                        Instr::I32ReinterpretF32 => {
                            let v = pop_f32(stack)?;
                            stack.push(Val::I32(v.to_bits() as i32));
                            frame.pc += 1;
                        }
                        Instr::I64ReinterpretF64 => {
                            let v = pop_f64(stack)?;
                            stack.push(Val::I64(v.to_bits() as i64));
                            frame.pc += 1;
                        }
                        Instr::F32ReinterpretI32 => {
                            let v = pop_i32(stack)?;
                            stack.push(Val::F32(f32::from_bits(v as u32)));
                            frame.pc += 1;
                        }
                        Instr::F64ReinterpretI64 => {
                            let v = pop_i64(stack)?;
                            stack.push(Val::F64(f64::from_bits(v as u64)));
                            frame.pc += 1;
                        }
                    }
                }
            }

            if let Some(next_frame) = next_frame_to_push {
                frames.push(next_frame);
                continue;
            }

            if returning {
                let mut done_frame = frames.pop().ok_or_else(|| WasmError::Trap("empty call stack".into()))?;
                let nr = done_frame.result_arity;
                if done_frame.stack.len() < nr {
                    return Err(WasmError::Trap("missing return values".into()));
                }
                let ret_vals = done_frame.stack.split_off(done_frame.stack.len() - nr);
                if let Some(caller) = frames.last_mut() {
                    caller.stack.extend(ret_vals);
                } else {
                    return Ok(ret_vals);
                }
            }
        }
    }

    fn invoke_host(
        &self,
        host_fn: HostFn,
        args: &[Val],
        host: &mut WasmHostCtx<'_>,
    ) -> Result<Vec<Val>, WasmError> {
        match host_fn {
            HostFn::PinRead => {
                let key = self.read_str(args[0].as_i32()?, args[1].as_i32()?)?;
                Ok(vec![Val::F64(host.pins.get(&key).copied().unwrap_or(0.0))])
            }
            HostFn::ParamRead => {
                let key = self.read_str(args[0].as_i32()?, args[1].as_i32()?)?;
                Ok(vec![Val::F64(host.params.get(&key).copied().unwrap_or(0.0))])
            }
            HostFn::CtrlRead => {
                let key = self.read_str(args[0].as_i32()?, args[1].as_i32()?)?;
                Ok(vec![Val::F64(host.controls.get(&key).copied().unwrap_or(0.0))])
            }
            HostFn::StateRead => {
                let key = self.read_str(args[0].as_i32()?, args[1].as_i32()?)?;
                Ok(vec![Val::F64(host.state.get(&key).copied().unwrap_or(0.0))])
            }
            HostFn::StateWrite => {
                let key = self.read_str(args[0].as_i32()?, args[1].as_i32()?)?;
                let val = args[2].as_f64()?;
                host.state.insert(key, val);
                Ok(Vec::new())
            }
            HostFn::PinWrite => {
                let key = self.read_str(args[0].as_i32()?, args[1].as_i32()?)?;
                let val = args[2].as_f64()?;
                host.pin_outputs.insert(key, val);
                Ok(Vec::new())
            }
            HostFn::TimeMs => Ok(vec![Val::F64(host.t_ms)]),
        }
    }
}

fn pop_i32(stack: &mut Vec<Val>) -> Result<i32, WasmError> {
    stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i32()
}
fn pop_i64(stack: &mut Vec<Val>) -> Result<i64, WasmError> {
    stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_i64()
}
fn pop_f32(stack: &mut Vec<Val>) -> Result<f32, WasmError> {
    stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_f32()
}
fn pop_f64(stack: &mut Vec<Val>) -> Result<f64, WasmError> {
    stack.pop().ok_or_else(|| WasmError::Trap("stack underflow".into()))?.as_f64()
}

fn bin_i32(stack: &mut Vec<Val>, f: impl FnOnce(i32, i32) -> i32) -> Result<(), WasmError> {
    let b = pop_i32(stack)?;
    let a = pop_i32(stack)?;
    stack.push(Val::I32(f(a, b)));
    Ok(())
}
fn bin_i64(stack: &mut Vec<Val>, f: impl FnOnce(i64, i64) -> i64) -> Result<(), WasmError> {
    let b = pop_i64(stack)?;
    let a = pop_i64(stack)?;
    stack.push(Val::I64(f(a, b)));
    Ok(())
}
fn cmp_i64(stack: &mut Vec<Val>, f: impl FnOnce(i64, i64) -> bool) -> Result<(), WasmError> {
    let b = pop_i64(stack)?;
    let a = pop_i64(stack)?;
    stack.push(Val::I32(i32::from(f(a, b))));
    Ok(())
}
fn cmp_f32(stack: &mut Vec<Val>, f: impl FnOnce(f32, f32) -> bool) -> Result<(), WasmError> {
    let b = pop_f32(stack)?;
    let a = pop_f32(stack)?;
    stack.push(Val::I32(i32::from(f(a, b))));
    Ok(())
}
fn cmp_f64(stack: &mut Vec<Val>, f: impl FnOnce(f64, f64) -> bool) -> Result<(), WasmError> {
    let b = pop_f64(stack)?;
    let a = pop_f64(stack)?;
    stack.push(Val::I32(i32::from(f(a, b))));
    Ok(())
}
fn un_f32(stack: &mut Vec<Val>, f: impl FnOnce(f32) -> f32) -> Result<(), WasmError> {
    let a = pop_f32(stack)?;
    stack.push(Val::F32(f(a)));
    Ok(())
}
fn bin_f32(stack: &mut Vec<Val>, f: impl FnOnce(f32, f32) -> f32) -> Result<(), WasmError> {
    let b = pop_f32(stack)?;
    let a = pop_f32(stack)?;
    stack.push(Val::F32(f(a, b)));
    Ok(())
}
fn un_f64(stack: &mut Vec<Val>, f: impl FnOnce(f64) -> f64) -> Result<(), WasmError> {
    let a = pop_f64(stack)?;
    stack.push(Val::F64(f(a)));
    Ok(())
}
fn bin_f64(stack: &mut Vec<Val>, f: impl FnOnce(f64, f64) -> f64) -> Result<(), WasmError> {
    let b = pop_f64(stack)?;
    let a = pop_f64(stack)?;
    stack.push(Val::F64(f(a, b)));
    Ok(())
}

// ── Binary Reader & Decoder ──────────────────────────────────────────────────

#[allow(dead_code)]
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

#[allow(dead_code)]
impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn eof(&self) -> bool {
        self.pos >= self.buf.len()
    }
    fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }
    fn read_u8(&mut self) -> Result<u8, WasmError> {
        let b = *self.buf.get(self.pos).ok_or_else(|| WasmError::InvalidBinary("unexpected EOF".into()))?;
        self.pos += 1;
        Ok(b)
    }
    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], WasmError> {
        let end = self.pos.checked_add(n).ok_or_else(|| WasmError::InvalidBinary("length overflow".into()))?;
        let slice = self.buf.get(self.pos..end).ok_or_else(|| WasmError::InvalidBinary("unexpected EOF".into()))?;
        self.pos = end;
        Ok(slice)
    }
    fn read_u32_leb(&mut self) -> Result<u32, WasmError> {
        let mut res = 0u32;
        let mut shift = 0u32;
        for _ in 0..5 {
            let b = self.read_u8()?;
            res |= u32::from(b & 0x7F) << shift;
            if (b & 0x80) == 0 {
                return Ok(res);
            }
            shift += 7;
        }
        Err(WasmError::InvalidBinary("malformed u32 LEB128".into()))
    }
    fn read_i32_leb(&mut self) -> Result<i32, WasmError> {
        let mut res = 0i32;
        let mut shift = 0u32;
        let mut byte = 0u8;
        for _ in 0..5 {
            byte = self.read_u8()?;
            res |= i32::from(byte & 0x7F) << shift;
            shift += 7;
            if (byte & 0x80) == 0 {
                break;
            }
        }
        if (byte & 0x80) != 0 {
            return Err(WasmError::InvalidBinary("malformed i32 LEB128".into()));
        }
        if shift < 32 && (byte & 0x40) != 0 {
            res |= !0i32 << shift;
        }
        Ok(res)
    }
    fn read_i64_leb(&mut self) -> Result<i64, WasmError> {
        let mut res = 0i64;
        let mut shift = 0u32;
        let mut byte = 0u8;
        for _ in 0..10 {
            byte = self.read_u8()?;
            res |= i64::from(byte & 0x7F) << shift;
            shift += 7;
            if (byte & 0x80) == 0 {
                break;
            }
        }
        if (byte & 0x80) != 0 {
            return Err(WasmError::InvalidBinary("malformed i64 LEB128".into()));
        }
        if shift < 64 && (byte & 0x40) != 0 {
            res |= !0i64 << shift;
        }
        Ok(res)
    }
    fn read_f32(&mut self) -> Result<f32, WasmError> {
        let b = self.read_bytes(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn read_f64(&mut self) -> Result<f64, WasmError> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn read_name(&mut self) -> Result<String, WasmError> {
        let len = self.read_u32_leb()? as usize;
        let b = self.read_bytes(len)?;
        std::str::from_utf8(b)
            .map(str::to_string)
            .map_err(|_| WasmError::InvalidBinary("invalid UTF-8 name".into()))
    }
}

#[allow(dead_code)]
fn checked_count(
    count: u32,
    remaining: usize,
    min_item_bytes: usize,
    max_items: usize,
    what: &str,
) -> Result<usize, WasmError> {
    let c = count as usize;
    if c > max_items || c.saturating_mul(min_item_bytes) > remaining {
        return Err(WasmError::InvalidBinary(format!(
            "{what} count {count} exceeds bounds (remaining {remaining})"
        )));
    }
    Ok(c)
}

#[allow(dead_code)]
fn parse_valtype(b: u8) -> Result<ValType, WasmError> {
    match b {
        0x7F => Ok(ValType::I32),
        0x7E => Ok(ValType::I64),
        0x7D => Ok(ValType::F32),
        0x7C => Ok(ValType::F64),
        _ => Err(WasmError::InvalidBinary(format!("unsupported valtype 0x{b:02X}"))),
    }
}

#[allow(dead_code)]
fn parse_blocktype(b: u8) -> Result<BlockType, WasmError> {
    match b {
        0x40 => Ok(BlockType::Empty),
        other => {
            let _ = parse_valtype(other)?;
            Ok(BlockType::Val)
        }
    }
}

#[allow(dead_code)]
fn eval_const_expr(r: &mut Reader<'_>, expected: ValType) -> Result<Val, WasmError> {
    let op = r.read_u8()?;
    let val = match op {
        0x41 => Val::I32(r.read_i32_leb()?),
        0x42 => Val::I64(r.read_i64_leb()?),
        0x43 => Val::F32(r.read_f32()?),
        0x44 => Val::F64(r.read_f64()?),
        _ => return Err(WasmError::InvalidBinary(format!("unsupported const expr opcode 0x{op:02X}"))),
    };
    let end = r.read_u8()?;
    if end != 0x0B {
        return Err(WasmError::InvalidBinary("expected end in const expr".into()));
    }
    match (expected, val) {
        (ValType::I32, Val::I32(_))
        | (ValType::I64, Val::I64(_))
        | (ValType::F32, Val::F32(_))
        | (ValType::F64, Val::F64(_)) => Ok(val),
        _ => Err(WasmError::InvalidBinary("const expr type mismatch".into())),
    }
}

#[allow(dead_code)]
fn read_memarg(r: &mut Reader<'_>) -> Result<u32, WasmError> {
    let _align = r.read_u32_leb()?;
    r.read_u32_leb()
}

#[allow(dead_code)]
fn parse_expr(r: &mut Reader<'_>) -> Result<Vec<Instr>, WasmError> {
    let mut code = Vec::new();
    enum CtrlKind {
        Func,
        Block,
        Loop,
        If { else_pc: Option<usize> },
    }
    let mut ctrl: Vec<(CtrlKind, usize)> = vec![(CtrlKind::Func, 0)];

    while !r.eof() {
        let op = r.read_u8()?;
        let pc = code.len();
        match op {
            0x00 => code.push(Instr::Unreachable),
            0x01 => code.push(Instr::Nop),
            0x02 => {
                let ty = parse_blocktype(r.read_u8()?)?;
                ctrl.push((CtrlKind::Block, pc));
                code.push(Instr::Block { ty, end_pc: 0 });
            }
            0x03 => {
                let ty = parse_blocktype(r.read_u8()?)?;
                ctrl.push((CtrlKind::Loop, pc));
                code.push(Instr::Loop { ty, end_pc: 0 });
            }
            0x04 => {
                let ty = parse_blocktype(r.read_u8()?)?;
                ctrl.push((CtrlKind::If { else_pc: None }, pc));
                code.push(Instr::If { ty, else_pc: None, end_pc: 0 });
            }
            0x05 => {
                let Some((CtrlKind::If { else_pc }, if_pc)) = ctrl.last_mut() else {
                    return Err(WasmError::InvalidBinary("unexpected `else`".into()));
                };
                if else_pc.is_some() {
                    return Err(WasmError::InvalidBinary("duplicate `else`".into()));
                }
                *else_pc = Some(pc);
                if let Instr::If { else_pc: ref mut ep, .. } = code[*if_pc] {
                    *ep = Some(pc);
                }
                code.push(Instr::Else { end_pc: 0 });
            }
            0x0B => {
                let Some((kind, open_pc)) = ctrl.pop() else {
                    return Err(WasmError::InvalidBinary("unexpected `end`".into()));
                };
                match kind {
                    CtrlKind::Func => {
                        code.push(Instr::End);
                        break;
                    }
                    CtrlKind::Block => {
                        if let Instr::Block { end_pc, .. } = &mut code[open_pc] {
                            *end_pc = pc;
                        }
                        code.push(Instr::End);
                    }
                    CtrlKind::Loop => {
                        if let Instr::Loop { end_pc, .. } = &mut code[open_pc] {
                            *end_pc = pc;
                        }
                        code.push(Instr::End);
                    }
                    CtrlKind::If { else_pc } => {
                        if let Instr::If { end_pc, .. } = &mut code[open_pc] {
                            *end_pc = pc;
                        }
                        if let Some(epc) = else_pc {
                            if let Instr::Else { end_pc } = &mut code[epc] {
                                *end_pc = pc;
                            }
                        }
                        code.push(Instr::End);
                    }
                }
            }
            0x0C => code.push(Instr::Br(r.read_u32_leb()?)),
            0x0D => code.push(Instr::BrIf(r.read_u32_leb()?)),
            0x0E => {
                let n = checked_count(r.read_u32_leb()?, r.remaining(), 1, 65_536, "br_table targets")?;
                let mut targets = Vec::with_capacity(n);
                for _ in 0..n {
                    targets.push(r.read_u32_leb()?);
                }
                let def = r.read_u32_leb()?;
                code.push(Instr::BrTable(targets, def));
            }
            0x0F => code.push(Instr::Return),
            0x10 => code.push(Instr::Call(r.read_u32_leb()?)),
            0x1A => code.push(Instr::Drop),
            0x1B => code.push(Instr::Select),
            0x20 => code.push(Instr::LocalGet(r.read_u32_leb()?)),
            0x21 => code.push(Instr::LocalSet(r.read_u32_leb()?)),
            0x22 => code.push(Instr::LocalTee(r.read_u32_leb()?)),
            0x23 => code.push(Instr::GlobalGet(r.read_u32_leb()?)),
            0x24 => code.push(Instr::GlobalSet(r.read_u32_leb()?)),
            0x28 => code.push(Instr::I32Load(read_memarg(r)?)),
            0x29 => code.push(Instr::I64Load(read_memarg(r)?)),
            0x2A => code.push(Instr::F32Load(read_memarg(r)?)),
            0x2B => code.push(Instr::F64Load(read_memarg(r)?)),
            0x2C => code.push(Instr::I32Load8S(read_memarg(r)?)),
            0x2D => code.push(Instr::I32Load8U(read_memarg(r)?)),
            0x2E => code.push(Instr::I32Load16S(read_memarg(r)?)),
            0x2F => code.push(Instr::I32Load16U(read_memarg(r)?)),
            0x36 => code.push(Instr::I32Store(read_memarg(r)?)),
            0x37 => code.push(Instr::I64Store(read_memarg(r)?)),
            0x38 => code.push(Instr::F32Store(read_memarg(r)?)),
            0x39 => code.push(Instr::F64Store(read_memarg(r)?)),
            0x3A => code.push(Instr::I32Store8(read_memarg(r)?)),
            0x3B => code.push(Instr::I32Store16(read_memarg(r)?)),
            0x3F => {
                let _ = r.read_u8()?;
                code.push(Instr::MemorySize);
            }
            0x40 => {
                let _ = r.read_u8()?;
                code.push(Instr::MemoryGrow);
            }
            0x41 => code.push(Instr::I32Const(r.read_i32_leb()?)),
            0x42 => code.push(Instr::I64Const(r.read_i64_leb()?)),
            0x43 => code.push(Instr::F32Const(r.read_f32()?)),
            0x44 => code.push(Instr::F64Const(r.read_f64()?)),
            0x45 => code.push(Instr::I32Eqz),
            0x46 => code.push(Instr::I32Eq),
            0x47 => code.push(Instr::I32Ne),
            0x48 => code.push(Instr::I32LtS),
            0x49 => code.push(Instr::I32LtU),
            0x4A => code.push(Instr::I32GtS),
            0x4B => code.push(Instr::I32GtU),
            0x4C => code.push(Instr::I32LeS),
            0x4D => code.push(Instr::I32LeU),
            0x4E => code.push(Instr::I32GeS),
            0x4F => code.push(Instr::I32GeU),
            0x50 => code.push(Instr::I64Eqz),
            0x51 => code.push(Instr::I64Eq),
            0x52 => code.push(Instr::I64Ne),
            0x53 => code.push(Instr::I64LtS),
            0x54 => code.push(Instr::I64LtU),
            0x55 => code.push(Instr::I64GtS),
            0x56 => code.push(Instr::I64GtU),
            0x57 => code.push(Instr::I64LeS),
            0x58 => code.push(Instr::I64LeU),
            0x59 => code.push(Instr::I64GeS),
            0x5A => code.push(Instr::I64GeU),
            0x5B => code.push(Instr::F32Eq),
            0x5C => code.push(Instr::F32Ne),
            0x5D => code.push(Instr::F32Lt),
            0x5E => code.push(Instr::F32Gt),
            0x5F => code.push(Instr::F32Le),
            0x60 => code.push(Instr::F32Ge),
            0x61 => code.push(Instr::F64Eq),
            0x62 => code.push(Instr::F64Ne),
            0x63 => code.push(Instr::F64Lt),
            0x64 => code.push(Instr::F64Gt),
            0x65 => code.push(Instr::F64Le),
            0x66 => code.push(Instr::F64Ge),
            0x67 => code.push(Instr::I32Clz),
            0x68 => code.push(Instr::I32Ctz),
            0x69 => code.push(Instr::I32Popcnt),
            0x6A => code.push(Instr::I32Add),
            0x6B => code.push(Instr::I32Sub),
            0x6C => code.push(Instr::I32Mul),
            0x6D => code.push(Instr::I32DivS),
            0x6E => code.push(Instr::I32DivU),
            0x6F => code.push(Instr::I32RemS),
            0x70 => code.push(Instr::I32RemU),
            0x71 => code.push(Instr::I32And),
            0x72 => code.push(Instr::I32Or),
            0x73 => code.push(Instr::I32Xor),
            0x74 => code.push(Instr::I32Shl),
            0x75 => code.push(Instr::I32ShrS),
            0x76 => code.push(Instr::I32ShrU),
            0x77 => code.push(Instr::I32Rotl),
            0x78 => code.push(Instr::I32Rotr),
            0x7C => code.push(Instr::I64Add),
            0x7D => code.push(Instr::I64Sub),
            0x7E => code.push(Instr::I64Mul),
            0x7F => code.push(Instr::I64DivS),
            0x80 => code.push(Instr::I64DivU),
            0x81 => code.push(Instr::I64RemS),
            0x82 => code.push(Instr::I64RemU),
            0x83 => code.push(Instr::I64And),
            0x84 => code.push(Instr::I64Or),
            0x85 => code.push(Instr::I64Xor),
            0x86 => code.push(Instr::I64Shl),
            0x87 => code.push(Instr::I64ShrS),
            0x88 => code.push(Instr::I64ShrU),
            0x89 => code.push(Instr::I64Rotl),
            0x8A => code.push(Instr::I64Rotr),
            0x8B => code.push(Instr::F32Abs),
            0x8C => code.push(Instr::F32Neg),
            0x8D => code.push(Instr::F32Ceil),
            0x8E => code.push(Instr::F32Floor),
            0x8F => code.push(Instr::F32Trunc),
            0x90 => code.push(Instr::F32Nearest),
            0x91 => code.push(Instr::F32Sqrt),
            0x92 => code.push(Instr::F32Add),
            0x93 => code.push(Instr::F32Sub),
            0x94 => code.push(Instr::F32Mul),
            0x95 => code.push(Instr::F32Div),
            0x96 => code.push(Instr::F32Min),
            0x97 => code.push(Instr::F32Max),
            0x98 => code.push(Instr::F32Copysign),
            0x99 => code.push(Instr::F64Abs),
            0x9A => code.push(Instr::F64Neg),
            0x9B => code.push(Instr::F64Ceil),
            0x9C => code.push(Instr::F64Floor),
            0x9D => code.push(Instr::F64Trunc),
            0x9E => code.push(Instr::F64Nearest),
            0x9F => code.push(Instr::F64Sqrt),
            0xA0 => code.push(Instr::F64Add),
            0xA1 => code.push(Instr::F64Sub),
            0xA2 => code.push(Instr::F64Mul),
            0xA3 => code.push(Instr::F64Div),
            0xA4 => code.push(Instr::F64Min),
            0xA5 => code.push(Instr::F64Max),
            0xA6 => code.push(Instr::F64Copysign),
            0xA7 => code.push(Instr::I32WrapI64),
            0xA8 => code.push(Instr::I32TruncF32S),
            0xA9 => code.push(Instr::I32TruncF32U),
            0xAA => code.push(Instr::I32TruncF64S),
            0xAB => code.push(Instr::I32TruncF64U),
            0xAC => code.push(Instr::I64ExtendI32S),
            0xAD => code.push(Instr::I64ExtendI32U),
            0xB2 => code.push(Instr::F32ConvertI32S),
            0xB3 => code.push(Instr::F32ConvertI32U),
            0xB6 => code.push(Instr::F32DemoteF64),
            0xB7 => code.push(Instr::F64ConvertI32S),
            0xB8 => code.push(Instr::F64ConvertI32U),
            0xB9 => code.push(Instr::F64ConvertI64S),
            0xBA => code.push(Instr::F64ConvertI64U),
            0xBB => code.push(Instr::F64PromoteF32),
            0xBC => code.push(Instr::I32ReinterpretF32),
            0xBD => code.push(Instr::I64ReinterpretF64),
            0xBE => code.push(Instr::F32ReinterpretI32),
            0xBF => code.push(Instr::F64ReinterpretI64),
            other => {
                return Err(WasmError::InvalidBinary(format!(
                    "unsupported WASM opcode 0x{other:02X}"
                )));
            }
        }
    }
    if !ctrl.is_empty() {
        return Err(WasmError::InvalidBinary("unterminated function body".into()));
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_leb_u32(out: &mut Vec<u8>, mut v: u32) {
        loop {
            let mut b = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn section(id: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![id];
        push_leb_u32(&mut out, payload.len() as u32);
        out.extend_from_slice(payload);
        out
    }

    fn wasm_bytes(sections: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        for s in sections {
            out.extend_from_slice(s);
        }
        out
    }

    fn push_str(out: &mut Vec<u8>, s: &str) {
        push_leb_u32(out, s.len() as u32);
        out.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn rejects_wasi_and_unknown_imports_with_e_y4010() {
        // Type 0: (i32, i32, i32, i32) -> i32
        let mut t = vec![1, 0x60, 4, 0x7F, 0x7F, 0x7F, 0x7F, 1, 0x7F];
        let _ = &mut t;
        let mut imp = vec![1];
        push_str(&mut imp, "wasi_snapshot_preview1");
        push_str(&mut imp, "fd_write");
        imp.push(0x00);
        imp.push(0x00);
        let bin = wasm_bytes(&[section(1, &t), section(2, &imp)]);
        let err = WasmModule::from_bytes(&bin).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("E-Y4010"), "expected E-Y4010, got {msg}");

        // Allowed module "env" but disallowed function name "system"
        let t2 = vec![1, 0x60, 0, 0];
        let mut imp2 = vec![1];
        push_str(&mut imp2, "env");
        push_str(&mut imp2, "sock_send");
        imp2.push(0x00);
        imp2.push(0x00);
        let bin2 = wasm_bytes(&[section(1, &t2), section(2, &imp2)]);
        let err2 = WasmModule::from_bytes(&bin2).unwrap_err();
        assert!(err2.to_string().contains("E-Y4010"));
    }

    #[test]
    fn rejects_bad_abi_version_with_e_y4011() {
        let t = vec![1, 0x60, 0, 1, 0x7F]; // () -> i32
        let f = vec![1, 0];
        let mut exp = vec![1];
        push_str(&mut exp, "zs_abi_version");
        exp.push(0x00);
        exp.push(0);
        let body = vec![0x00, 0x41, 0x02, 0x0B]; // i32.const 2; end
        let mut code = vec![1];
        push_leb_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
        let bin = wasm_bytes(&[section(1, &t), section(3, &f), section(7, &exp), section(10, &code)]);
        let m = Arc::new(WasmModule::from_bytes(&bin).unwrap());
        let err = WasmInstance::instantiate(m).unwrap_err();
        assert!(err.to_string().contains("E-Y4011"), "got {err}");
    }

    #[test]
    fn traps_on_fuel_exhaustion_and_oob_memory() {
        // Infinite loop inside zs_step(f64)
        let t = vec![1, 0x60, 1, 0x7C, 0];
        let f = vec![1, 0];
        let mem = vec![1, 0, 1];
        let mut exp = vec![1];
        push_str(&mut exp, "zs_step");
        exp.push(0x00);
        exp.push(0);
        // loop (0x03 0x40), br 0 (0x0C 0x00), end (0x0B), end (0x0B)
        let loop_body = vec![0x00, 0x03, 0x40, 0x0C, 0x00, 0x0B, 0x0B];
        let mut code = vec![1];
        push_leb_u32(&mut code, loop_body.len() as u32);
        code.extend_from_slice(&loop_body);
        let bin = wasm_bytes(&[
            section(1, &t),
            section(3, &f),
            section(5, &mem),
            section(7, &exp),
            section(10, &code),
        ]);
        let m = Arc::new(WasmModule::from_bytes(&bin).unwrap());
        let mut inst = WasmInstance::instantiate(m).unwrap();
        let mut st = BTreeMap::new();
        let mut outs = BTreeMap::new();
        let empty = BTreeMap::new();
        let err = inst.step_with_fuel(0.0, 500, &empty, &empty, &empty, &mut st, &mut outs).unwrap_err();
        assert!(err.to_string().contains("fuel exhausted"), "got {err}");

        // Out-of-bounds memory read: i32.const 65536 (1 page = 65536), i32.load 0, drop, end
        let mut oob_body = vec![0x00, 0x41];
        // 65536 in signed LEB128 = 0x80 0x80 0x04
        oob_body.extend_from_slice(&[0x80, 0x80, 0x04, 0x28, 0x02, 0x00, 0x1A, 0x0B]);
        let mut code2 = vec![1];
        push_leb_u32(&mut code2, oob_body.len() as u32);
        code2.extend_from_slice(&oob_body);
        let bin2 = wasm_bytes(&[
            section(1, &t),
            section(3, &f),
            section(5, &mem),
            section(7, &exp),
            section(10, &code2),
        ]);
        let m2 = Arc::new(WasmModule::from_bytes(&bin2).unwrap());
        let mut inst2 = WasmInstance::instantiate(m2).unwrap();
        let err2 = inst2.step(0.0, &empty, &empty, &empty, &mut st, &mut outs).unwrap_err();
        assert!(err2.to_string().contains("out of bounds"), "got {err2}");
    }

    #[test]
    fn memory_capped_at_16_pages() {
        let mem = vec![1, 0, 17]; // 17 pages -> rejected
        let bin = wasm_bytes(&[section(5, &mem)]);
        let err = WasmModule::from_bytes(&bin).unwrap_err();
        assert!(err.to_string().contains("16 page cap"), "got {err}");
    }

    #[test]
    fn self_recursive_zs_step_traps_call_stack_exhausted_without_overflow() {
        // Self-recursive zs_step(f64): local.get 0; call 0; end
        let t = vec![1, 0x60, 1, 0x7C, 0];
        let f = vec![1, 0];
        let mut exp = vec![1];
        push_str(&mut exp, "zs_step");
        exp.push(0x00);
        exp.push(0);
        let rec_body = vec![0x00, 0x20, 0x00, 0x10, 0x00, 0x0B];
        let mut code = vec![1];
        push_leb_u32(&mut code, rec_body.len() as u32);
        code.extend_from_slice(&rec_body);
        let bin = wasm_bytes(&[section(1, &t), section(3, &f), section(7, &exp), section(10, &code)]);
        let m = Arc::new(WasmModule::from_bytes(&bin).unwrap());
        let mut inst = WasmInstance::instantiate(m).unwrap();
        let mut st = BTreeMap::new();
        let mut outs = BTreeMap::new();
        let empty = BTreeMap::new();
        // Run on a tiny-stack thread (256 KiB) to prove heap trampoline never overflows native stack
        let err = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || inst.step(0.0, &empty, &empty, &empty, &mut st, &mut outs))
            .unwrap()
            .join()
            .unwrap()
            .unwrap_err();
        assert!(
            matches!(err, WasmError::Trap(ref s) if s.contains("call stack")),
            "expected call stack trap, got {err:?}"
        );
    }

    #[test]
    fn crafted_huge_br_table_and_type_counts_reject_cleanly_without_oom() {
        // Crafted br_table with count = 0xFFFF_FFFF
        let t = vec![1, 0x60, 0, 0];
        let f = vec![1, 0];
        let mut body = vec![0x00, 0x41, 0x00, 0x0E]; // i32.const 0; br_table ...
        push_leb_u32(&mut body, 0xFFFF_FFFF);
        body.push(0x00);
        body.push(0x0B);
        let mut code = vec![1];
        push_leb_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
        let bin = wasm_bytes(&[section(1, &t), section(3, &f), section(10, &code)]);
        let err = WasmModule::from_bytes(&bin).unwrap_err();
        assert!(matches!(err, WasmError::InvalidBinary(_)), "got {err:?}");

        // Crafted type section with np = 0xFFFF_FFFF
        let mut bad_t = vec![1, 0x60];
        push_leb_u32(&mut bad_t, 0xFFFF_FFFF);
        let bin2 = wasm_bytes(&[section(1, &bad_t)]);
        let err2 = WasmModule::from_bytes(&bin2).unwrap_err();
        assert!(matches!(err2, WasmError::InvalidBinary(_)), "got {err2:?}");
    }
}
