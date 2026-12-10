#!/usr/bin/env python3
"""zhul-simulation spec 校验门禁：让 spec/ 里的契约与 components/ 下的参考元器件包保持一致。

为什么需要它：设计文档里的 YAML 示例如果没人真的读一遍，几个月后就会与 schema 悄悄漂移，
而「漂移的示例」比没有示例更糟——实现者会照着错的抄。本脚本把下面四件事变成 CI 断言：

  1 结构：每个描述文件必填字段、取值域、类型正确（依赖为零，不需要 PyYAML / jsonschema）；
  2 交叉引用：component.yaml 指向的 model / symbol / footprint / view 文件必须真实存在；
  3 引脚一致性：symbol 的引脚、footprint 的 pin_map 必须与 component.pins 对得上；
  4 覆盖：每个**代码型**元器件必须声明实现哪些接口，且每个元器件必须至少有一条测试用例。

注意：spec/schema/*.json 是给实现者用的规范性契约，最终校验由实现侧的标准 JSON Schema
校验器负责（Rust 侧）。本脚本额外做一件事：检查这些 schema 自身可解析、`$ref` 都能解析到
已定义的 `$defs`，避免「契约里有笔误」这类问题。

用法：
  python3 tools/check-spec.py            # 校验，任一项失败退出码非 0
  python3 tools/check-spec.py -v         # 打印每条通过的检查
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPEC_SCHEMA = ROOT / "spec" / "schema"
COMPONENTS = ROOT / "components"
# MCU 型号包与元器件包**同格式**（component.yaml + model/ + tests/），但物理分开放：
# 目录结构本身就在说明「型号不是电路元件」（见 docs/04§2.1）。
MODELS_MCU = ROOT / "models" / "mcu"
TESTS_CIRCUIT = ROOT / "tests" / "circuit"
# 固件 E2E 用例：一份固件在一张完整电路上的端到端行为（见 docs/19-固件E2E测试分类.md）
TESTS_E2E = ROOT / "tests" / "e2e"
E2E_CLASSES = {
    "boot", "register_timing", "timing_schedule", "protocol", "interrupt_race",
    "resource_budget", "business_scenario", "fault_recovery", "long_run_equivalence",
}
# 注入点是「环境控制面」，必须闭集，否则每加一种故障就要改内核（docs/19§5.1）
E2E_INJECT_KINDS = {
    "irq", "uart.rx", "uart.frame_error", "i2c.nack", "i2c.stretch", "bus.stall",
    # 器件"应答脚本"：把从机的真实回包喂进来（I2C/SPI 从机）
    "i2c.slave", "spi.slave",
    "adc.value", "gpio.inject", "input.button", "power.brownout",
    "fault.hardfault", "reset.watchdog", "stress.buffer_full",
}

VERBOSE = "-v" in sys.argv or "--verbose" in sys.argv
errors: list[str] = []
checked = 0
# category == "mcu" 的包：它们是型号，不是电路元件（见 docs/04§2.1）
mcu_components: set[str] = set()


# ── 零依赖 YAML 子集解析 ─────────────────────────────────────────────────────
# 只支持本项目描述文件用到的写法：块映射、块序列、行内 map/list、引号标量、注释、块标量。
# 不支持锚点 / 别名 / 多文档 / 复杂流式嵌套 —— 一旦文件里出现，解析会报错而不是静默出错。

class YamlError(Exception):
    pass


class _Block(str):
    """块标量（`>` / `|`）的标记类型。"""


def _strip_comment(line: str) -> str:
    out, quote = [], None
    for ch in line:
        if quote:
            out.append(ch)
            if ch == quote:
                quote = None
            continue
        if ch in "\"'":
            quote = ch
            out.append(ch)
        elif ch == "#" and (not out or out[-1] in " \t"):
            break
        else:
            out.append(ch)
    return "".join(out).rstrip()


def _scalar(text: str):
    text = text.strip()
    if text == "":
        return None
    if text[0] in "\"'" and text[-1] == text[0] and len(text) >= 2:
        return text[1:-1]
    low = text.lower()
    if low in ("true", "false"):
        return low == "true"
    if low in ("null", "~"):
        return None
    if text.startswith("[") or text.startswith("{"):
        try:
            return json.loads(text.replace("'", '"'))
        except json.JSONDecodeError:
            pass
    if re.fullmatch(r"-?\d+", text):
        return int(text)
    if re.fullmatch(r"-?\d+\.\d*([eE][-+]?\d+)?", text) or re.fullmatch(r"-?\d+[eE][-+]?\d+", text):
        return float(text)
    return text


def parse_yaml(text: str):
    raw_lines = []
    for i, line in enumerate(text.splitlines()):
        stripped = _strip_comment(line)
        if stripped.strip() == "":
            continue
        indent = len(stripped) - len(stripped.lstrip(" "))
        if "\t" in stripped[:indent]:
            raise YamlError(f"第 {i + 1} 行：缩进不得使用制表符")
        raw_lines.append((indent, stripped.strip(), i + 1))

    def parse_block(pos: int, indent: int):
        if pos >= len(raw_lines):
            return None, pos
        items = None  # None = 尚未判定；True = 序列；False = 映射
        seq: list = []
        mapping: dict = {}
        while pos < len(raw_lines):
            cur_indent, content, lineno = raw_lines[pos]
            if cur_indent < indent:
                break
            if cur_indent > indent:
                raise YamlError(f"第 {lineno} 行：缩进意外加深")
            is_seq = content.startswith("- ") or content == "-"
            if items is None:
                items = is_seq
            if is_seq != items:
                raise YamlError(f"第 {lineno} 行：序列与映射不得混用")
            if items:
                rest = content[1:].strip()
                if rest == "":
                    value, pos = parse_block(pos + 1, indent + 2)
                    seq.append(value)
                    continue
                if ":" in rest and not rest.startswith(("\"", "'", "[")):
                    # 序列项里内联映射：`- id: x` / `- {a: 1}`
                    key, _, val = rest.partition(":")
                    entry: dict = {key.strip(): _scalar(val) if val.strip() else None}
                    pos += 1
                    # 后续同级的 `key: value` 属于同一个映射项
                    while pos < len(raw_lines):
                        ni, nc, nl = raw_lines[pos]
                        if ni <= indent:
                            break
                        # 同级的下一个列表项（`- key: ...`）属于新项，不属于本映射
                        if nc.startswith("- ") and ni <= indent + 2:
                            break
                        k2, _, v2 = nc.partition(":")
                        v2 = v2.strip()
                        if v2 in (">", "|", ">-", "|-"):
                            block, pos = _read_block_scalar(
                                pos + 1, ni, folded=v2.startswith(">")
                            )
                            entry[k2.strip()] = _Block(block)
                            continue
                        if v2 == "":
                            sub, pos = parse_block(pos + 1, ni + 2)
                            entry[k2.strip()] = sub
                            continue
                        entry[k2.strip()] = _scalar(v2)
                        pos += 1
                    seq.append(entry)
                    continue
                seq.append(_scalar(rest))
                pos += 1
                continue
            key, sep, val = content.partition(":")
            if not sep:
                raise YamlError(f"第 {lineno} 行：映射项缺少 `:`")
            key = key.strip()
            val = val.strip()
            if val in (">", "|", ">-", "|-"):
                block, pos = _read_block_scalar(pos + 1, indent, folded=val.startswith(">"))
                mapping[key] = _Block(block)
                continue
            if val == "":
                value, pos = parse_block(pos + 1, indent + 2)
                mapping[key] = value
                continue
            mapping[key] = _scalar(val)
            pos += 1
        return (seq if items else mapping), pos

    def _read_block_scalar(pos: int, parent_indent: int, folded: bool):
        chunks = []
        while pos < len(raw_lines):
            cur_indent, content, _ = raw_lines[pos]
            if cur_indent <= parent_indent:
                break
            chunks.append(content)
            pos += 1
        return (" " if folded else "\n").join(chunks), pos

    value, _ = parse_block(0, raw_lines[0][0] if raw_lines else 0)
    return value


def load_yaml(path: Path):
    try:
        return parse_yaml(path.read_text(encoding="utf-8"))
    except YamlError as exc:
        fail(path, f"YAML 解析失败：{exc}")
        return None


def rel(path: Path) -> str:
    return str(path.relative_to(ROOT))


def fail(path: Path | None, message: str) -> None:
    errors.append(f"{rel(path) if path else ''}: {message}")


def ok(message: str) -> None:
    if VERBOSE:
        print(f"  ok  {message}")


def require(cond: bool, path: Path, message: str) -> bool:
    if not cond:
        fail(path, message)
    return cond


# ── 各文件类型的结构校验 ────────────────────────────────────────────────────

PIN_TYPES = {
    "power_in", "power_out", "ground", "input", "output", "bidirectional",
    "open_collector", "open_emitter", "analog", "passive", "nc",
}
MODEL_TYPES = {"declarative", "code", "composite"}
CATEGORIES = {
    "passive", "indicator", "interactive", "semiconductor", "display", "sensor",
    "memory", "module", "power", "mcu", "connector",
}
INTERFACES = {"electrical", "logic_protocol", "runtime_event"}
FIDELITY = {"logic", "simplified_electrical", "continuous_time", "advanced"}
MODEL_KINDS = {
    "resistor", "capacitor", "inductor", "led", "diode", "switch", "bjt",
    "mosfet", "buzzer", "dc_source", "composite", "no_connect",
}
KINDS_REQUIRED_FIELDS = {
    "resistor": ["terminals", "resistance"],
    "capacitor": ["terminals", "capacitance"],
    "inductor": ["terminals", "inductance"],
    "led": ["terminals", "forward_voltage_v", "brightness_curve"],
    "diode": ["terminals"],
    "switch": ["terminals"],
    "bjt": ["terminals", "polarity"],
    "mosfet": ["terminals", "channel"],
    "buzzer": ["terminals", "buzzer_type"],
    "dc_source": ["terminals", "voltage"],
    "composite": ["netlist"],
    "no_connect": [],
}
ID_RE = re.compile(r"^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$")
PIN_ID_RE = re.compile(r"^[A-Za-z][A-Za-z0-9_]*$")
VER_RE = re.compile(r"^\d+\.\d+\.\d+$")
API_VER_RE = re.compile(r"^\d+\.\d+$")


def check_component(path: Path) -> dict | None:
    global checked
    checked += 1
    doc = load_yaml(path)
    if not isinstance(doc, dict):
        return None
    comp = doc.get("component")
    if not require(isinstance(comp, dict), path, "缺少 component 段"):
        return None
    for field in ("id", "name", "category", "model_type", "version"):
        require(field in comp, path, f"component.{field} 缺失")
    cid = comp.get("id", "")
    require(bool(ID_RE.match(str(cid))), path, f"component.id 不符合命名空间规则：{cid!r}")
    require(comp.get("category") in CATEGORIES, path, f"component.category 非法：{comp.get('category')!r}")
    require(comp.get("model_type") in MODEL_TYPES, path, f"component.model_type 非法：{comp.get('model_type')!r}")
    require(bool(VER_RE.match(str(comp.get("version", "")))), path, "component.version 必须是 x.y.z")
    for k in ("pins",):
        require(isinstance(doc.get(k), list) and doc[k], path, f"缺少非空的 {k} 列表")

    pin_ids: set[str] = set()
    for pin in doc.get("pins") or []:
        if not isinstance(pin, dict):
            fail(path, "pins 项必须是映射")
            continue
        pid = pin.get("id")
        require(isinstance(pid, str) and bool(PIN_ID_RE.match(pid)), path, f"引脚 id 非法：{pid!r}")
        if pid in pin_ids:
            fail(path, f"引脚 id 重复：{pid}")
        pin_ids.add(pid)
        et = pin.get("electrical_type")
        require(et in PIN_TYPES, path, f"引脚 {pid} 的 electrical_type 非法：{et!r}")
        caps = pin.get("capabilities") or []
        require(isinstance(caps, list), path, f"引脚 {pid} 的 capabilities 必须是列表")

    # 参数段
    params = doc.get("parameters") or {}
    if params and not isinstance(params, dict):
        fail(path, "parameters 必须是映射")
        params = {}
    for name, spec in params.items():
        if not isinstance(spec, dict):
            fail(path, f"参数 {name} 的定义必须是映射")
            continue
        ptype = spec.get("type")
        require(ptype in {"quantity", "int", "bool", "string", "enum"}, path, f"参数 {name} 的 type 非法：{ptype!r}")
        if ptype == "quantity":
            require(bool(spec.get("unit")), path, f"数量参数 {name} 必须带 unit")
        if ptype == "enum":
            require(bool(spec.get("values")), path, f"枚举参数 {name} 必须带 values")

    # 模型引用：接口声明与设备能力
    model = doc.get("model")
    if require(isinstance(model, dict), path, "缺少 model 段"):
        require(model.get("kind") in MODEL_TYPES, path, f"model.kind 非法：{model.get('kind')!r}")
        ifaces = model.get("interfaces") or []
        require(isinstance(ifaces, list), path, "model.interfaces 必须是列表")
        for i in ifaces:
            require(i in INTERFACES, path, f"model.interfaces 含未知接口：{i!r}")
        if comp.get("model_type") == "code":
            require(bool(ifaces), path, "代码型元器件必须声明 model.interfaces（实现哪一类接口）")
            require(bool(model.get("entry")), path, "代码型元器件必须声明 model.entry")
        for cap in model.get("capabilities_used") or []:
            require(
                re.match(r"^(audio|display|input|clock|trace)\.[a-z_]+$", str(cap)) is not None,
                path,
                f"capabilities_used 含未知能力：{cap!r}",
            )

    # 运行时 API 版本
    api = doc.get("runtime_api")
    if api:
        require(isinstance(api, dict), path, "runtime_api 必须是映射")
        for key, val in api.items():
            require(key in {"electrical", "logic_protocol", "runtime_event", "device_capability"},
                    path, f"runtime_api 含未知接口版本：{key!r}")
            require(bool(API_VER_RE.match(str(val))), path, f"runtime_api.{key} 必须是 x.y")

    # 交叉引用：引用的文件必须存在
    refs: list[tuple[str, str, dict]] = []
    if isinstance(model, dict) and model.get("kind") in ("declarative", "code", "composite") and model.get("file"):
        refs.append(("model", model["file"], model))
    for item in doc.get("symbols") or []:
        if isinstance(item, dict) and item.get("file"):
            refs.append(("symbol", item["file"], item))
    for item in doc.get("footprints") or []:
        if isinstance(item, dict) and item.get("file"):
            refs.append(("footprint", item["file"], item))
    for item in doc.get("views") or []:
        if isinstance(item, dict) and item.get("file"):
            refs.append(("view", item["file"], item))
    for kind, target, item in refs:
        target_path = (path.parent / target).resolve()
        if "{param}" in str(target):
            continue
        if not target_path.exists():
            fail(path, f"{kind} 引用的文件不存在：{target}")
        # pin_map 覆盖
        if kind == "footprint" and isinstance(item.get("pin_map"), dict):
            mapped = set(item["pin_map"].keys())
            missing = pin_ids - mapped
            extra = mapped - pin_ids
            require(not missing, path, f"封装 {item.get('name')} 的 pin_map 漏了引脚：{sorted(missing)}")
            require(not extra, path, f"封装 {item.get('name')} 的 pin_map 含未知引脚：{sorted(extra)}")
    return {
        "id": comp.get("id"),
        "path": path,
        "pin_ids": pin_ids,
        "model_type": comp.get("model_type"),
        "category": comp.get("category"),
    }


def check_model(path: Path) -> None:
    global checked
    checked += 1
    doc = load_yaml(path)
    if not isinstance(doc, dict):
        return
    model = doc.get("model")
    if not require(isinstance(model, dict), path, "缺少 model 段"):
        return
    kind = model.get("kind")
    require(kind in MODEL_KINDS, path, f"model.kind 非法（闭集）：{kind!r}")
    require(model.get("fidelity") in FIDELITY, path, f"model.fidelity 非法：{model.get('fidelity')!r}")
    for field in KINDS_REQUIRED_FIELDS.get(kind, []):
        require(model.get(field) is not None, path, f"kind={kind} 的模型缺少必填字段 {field}")
    # LED 的亮度曲线必须存在且是已知类型：这是「电气→呈现」的唯一合法通路
    if kind == "led":
        curve = model.get("brightness_curve")
        if require(isinstance(curve, dict), path, "LED 必须有 brightness_curve"):
            require(curve.get("kind") in {"linear_current", "gamma", "lookup"},
                    path, f"brightness_curve.kind 非法：{curve.get('kind')!r}")


def check_symbol(path: Path, component_pins: set[str] | None) -> None:
    global checked
    checked += 1
    doc = load_yaml(path)
    if not isinstance(doc, dict):
        return
    symbol = doc.get("symbol")
    if not require(isinstance(symbol, dict), path, "缺少 symbol 段"):
        return
    require(bool(symbol.get("graphics")), path, "symbol.graphics 不得为空")
    pins = symbol.get("pins")
    if not require(isinstance(pins, list) and pins, path, "symbol.pins 不得为空"):
        return
    symbol_pins = set()
    for pin in pins:
        if not isinstance(pin, dict):
            fail(path, "symbol.pins 项必须是映射")
            continue
        pid = pin.get("id")
        require(isinstance(pid, str), path, "symbol 引脚缺少 id")
        symbol_pins.add(pid)
        require(isinstance(pin.get("at"), list) and len(pin["at"]) == 2,
                path, f"symbol 引脚 {pid} 的 at 必须是 [x, y]")
    if component_pins is not None:
        unknown = symbol_pins - component_pins
        require(not unknown, path, f"symbol 含 component.yaml 未定义的引脚：{sorted(unknown)}")
        # 少了也算错：不画某个引脚必须显式写 `hidden: true`，不能从符号里省略 ——
        # 省略会让「原理图上少了一个 GND」这类错误无法被发现（见 docs/10-封装符号与外观.md§4）。
        omitted = component_pins - symbol_pins
        require(not omitted, path, f"symbol 漏了 component.yaml 里的引脚（不画请写 hidden: true）：{sorted(omitted)}")


def check_footprint(path: Path) -> None:
    global checked
    checked += 1
    doc = load_yaml(path)
    if not isinstance(doc, dict):
        return
    fp = doc.get("footprint")
    if not require(isinstance(fp, dict), path, "缺少 footprint 段"):
        return
    require(fp.get("mounting") in {"through_hole", "smd", "module", "virtual"},
            path, f"footprint.mounting 非法：{fp.get('mounting')!r}")
    pads = fp.get("pads")
    if not require(isinstance(pads, list) and pads, path, "footprint.pads 不得为空"):
        return
    for pad in pads:
        if not isinstance(pad, dict):
            fail(path, "pads 项必须是映射")
            continue
        require(bool(pad.get("name")), path, "焊盘缺少 name")
        if fp.get("mounting") == "through_hole":
            require(pad.get("drill") is not None, path, f"通孔焊盘 {pad.get('name')} 缺少 drill")


def check_view(path: Path) -> None:
    global checked
    checked += 1
    doc = load_yaml(path)
    if not isinstance(doc, dict):
        return
    view = doc.get("view")
    if not require(isinstance(view, dict), path, "缺少 view 段"):
        return
    render = view.get("render")
    if require(isinstance(render, dict), path, "view.render 必须是映射"):
        require(render.get("kind") in {"svg", "raster", "procedural", "text_grid"},
                path, f"view.render.kind 非法：{render.get('kind')!r}")
    # 绑定不得引用引脚逻辑电平：这条是架构红线，用文本规则守住
    for binding in view.get("bindings") or []:
        if not isinstance(binding, dict):
            continue
        source = str(binding.get("source", ""))
        require(source.startswith("component."),
                path, f"view 绑定的 source 必须来自模型物理量（component.*），得到：{source!r}")
        require("level" not in source and "pin" not in source,
                path, f"view 绑定不得直接引用引脚电平：{source!r}")


ASSERTION_TYPES = {
    "pin_state", "voltage_range", "current_range", "resistance_check", "event_sequence",
    "time_interval", "pulse_width", "frequency_range", "framebuffer_match",
    "audio_signal_check", "state_stability",
}


def check_circuit_test(path: Path, known_components: set[str]) -> None:
    global checked
    checked += 1
    doc = load_yaml(path)
    if not isinstance(doc, dict):
        return
    # tests/circuit/ 下同时放工程清单（*.zs.yaml）与网表（*.net.yaml）；
    # 它们不是元器件用例，结构由 zs-project.schema.json 约束，这里只确认关键段存在。
    if path.name.endswith(".zs.yaml"):
        require(isinstance(doc.get("image"), dict), path, "工程清单缺少 image 段（zhul-simulation吃的是编译产物）")
        require(isinstance(doc.get("mcu"), dict), path, "工程清单缺少 mcu 段")
        require(isinstance(doc.get("project"), dict), path, "工程清单缺少 project 段")
        for item in doc.get("components") or []:
            if isinstance(item, dict) and item.get("ref") and str(item["ref"]) in known_components:
                ok(f"{rel(path)} 引用已注册元器件 {item['ref']}")
        return
    if path.name.endswith(".net.yaml"):
        require(isinstance(doc.get("nets"), list) and doc["nets"], path, "网表缺少 nets")
        require(isinstance(doc.get("elements"), list) and doc["elements"], path, "网表缺少 elements")
        for net in doc["nets"]:
            if isinstance(net, dict):
                require(bool(net.get("name")), path, "网络缺少 name")
                require(isinstance(net.get("nodes"), list) and net["nodes"], path,
                        f"网络 {net.get('name')} 缺少 nodes")
        # MCU 型号不是电路元件：它由 yz.toml 的 mcu.model 引用，不能出现在 circuit/elements 里（E-Y3003）。
        for el in doc["elements"]:
            ref = el.get("component") if isinstance(el, dict) else None
            require(
                ref not in mcu_components,
                path,
                f"把 MCU 型号当电路元件实例化了：{ref!r}（型号由 yz.toml 的 mcu.model 引用，见 docs/04§2.1）",
            )
        return
    test = doc.get("test")
    if not require(isinstance(test, dict), path, "缺少 test 段"):
        return
    for field in ("id", "component"):
        require(bool(test.get(field)), path, f"test.{field} 缺失")
    if test.get("component") not in known_components:
        fail(path, f"test.component 指向未注册的元器件：{test.get('component')!r}")
    if test.get("level"):
        require(test["level"] in {"definition", "model_unit", "time_behavior", "circuit_integration"},
                path, f"test.level 非法：{test['level']!r}")
    assertions = test.get("assertions")
    if not require(isinstance(assertions, list) and assertions, path, "test.assertions 不得为空"):
        return
    needs_numeric_tolerance = {"voltage_range", "current_range", "resistance_check",
                              "frequency_range", "time_interval", "pulse_width",
                              "audio_signal_check", "framebuffer_match"}
    for a in assertions:
        if not isinstance(a, dict):
            fail(path, "assertions 项必须是映射")
            continue
        atype = a.get("type")
        require(atype in ASSERTION_TYPES, path, f"断言类型非法：{atype!r}")
        if atype in needs_numeric_tolerance and atype != "pin_state":
            # 仿真不是真机：容差必须显式写出（见 docs/15§5）
            require("tolerance" in a, path, f"断言 {atype} 必须显式给出 tolerance（默认零容差是假精度）")
    # 求解器配置不得出现「按配置回填期望值」的字段
    for banned in ("expected_value", "force_result", "assume_converged"):
        if banned in json.dumps(doc, ensure_ascii=False):
            fail(path, f"测试用例出现禁止字段 {banned!r}：期望值必须由求解器算出")


def check_schemas() -> None:
    global checked
    seen_defs: dict[Path, set[str]] = {}
    files = sorted(SPEC_SCHEMA.glob("*.json"))
    require(bool(files), SPEC_SCHEMA, "spec/schema 下没有任何 schema")
    for path in files:
        checked += 1
        try:
            doc = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            fail(path, f"JSON 解析失败：{exc}")
            continue
        require("$schema" in doc and "$id" in doc, path, "schema 缺少 $schema / $id")
        defs = set((doc.get("$defs") or {}).keys())
        if "electrical_types" in doc:
            defs |= set(doc["electrical_types"].keys())
        seen_defs[path] = defs
    # $ref 解析：#/$defs/x 必须存在于同文件；跨文件引用只检查目标文件存在
    for path in files:
        doc = json.loads(path.read_text(encoding="utf-8"))
        for ref in re.findall(r'"\$ref"\s*:\s*"([^"]+)"', json.dumps(doc)):
            if ref.startswith("#/$defs/"):
                name = ref.split("/")[-1]
                require(name in seen_defs.get(path, set()),
                        path, f"$ref 指向未定义的 $defs：{name}")
            elif ref.endswith(".json"):
                require((path.parent / Path(ref).name).exists(), path, f"$ref 指向不存在的文件：{ref}")


def check_trace_example(path: Path) -> None:
    global checked
    checked += 1
    lines = path.read_text(encoding="utf-8").splitlines()
    require(bool(lines), path, "trace 示例为空")
    kinds = set()
    for i, line in enumerate(lines, 1):
        if not line.strip():
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError as exc:
            fail(path, f"第 {i} 行不是合法 JSON：{exc}")
            continue
        require("t_us" in event, path, f"第 {i} 行缺少 t_us（虚拟时间戳必须显式）")
        require("kind" in event, path, f"第 {i} 行缺少 kind")
        kinds.add(event.get("kind"))
    # 装载阶段就失败（run_stop.reason == "fault" 且 t_us == 0）时不会出现求解与能力事件，
    # 这类 trace 是合法且必要的（它记录的正是"拒绝启动"）。
    events = [json.loads(l) for l in lines if l.strip()]
    failed_at_load = any(
        e.get("kind") == "run_stop" and e.get("reason") == "fault" and e.get("t_us", 0) == 0
        for e in events
    )
    # 提前停止是**合法**的：reason ∈ {peripheral_access, breakpoint, fault, virtual_time_limit}
    # 都表示"固件跑到某个边界就停下了"，此时求解器与能力事件根本不会出现。
    # **2026-11-16 补**：`cycle_budget` / `step_budget` 是"预算用尽"的收尾（MCS-51 等
    # 非电路核没有求解器事件），与 virtual_time_limit 同义，同样不该要求 cosim 事件。
    # 门禁要区分"提前停下"与"跑满但缺事件"——后者才是缺陷。
    stops = [e for e in events if e.get("kind") == "run_stop"]
    # 2026-11-16 补：`cycle_budget` / `step_budget` = "预算用尽"的收尾（MCS-51 等非电路核
    # 没有求解器事件），与 virtual_time_limit 同义，同样不该要求 cosim 事件。
    stopped_early = any(
        e.get("reason")
        in (
            "peripheral_access",
            "breakpoint",
            "fault",
            "virtual_time_limit",
            "cycle_budget",
            "step_budget",
        )
        for e in stops
    )
    if failed_at_load:
        require("diagnostic" in kinds, path, "装载失败的 trace 必须包含 diagnostic 事件（否则说不出为什么失败）")
    elif not stopped_early:
        for want in ("component_current", "net_solved", "capability_sink"):
            require(want in kinds, path, f"trace 示例缺少关键事件类型：{want}")
    # 时间戳必须单调不减
    times = [json.loads(l)["t_us"] for l in lines if l.strip()]
    require(times == sorted(times), path, "trace 的虚拟时间戳必须单调不减")

    # 期望 trace 必须与同名工程清单自洽：run_stop 落在 virtual_time_limit 上。
    # 否则「回归通过」无从谈起（docs/13§3.2 把它列为 yz check 的门禁规则之一）。
    project = path.with_name(path.name.replace(".trace.jsonl", ".zs.yaml"))
    if not project.exists():
        return
    doc = load_yaml(project)
    limit = None
    if isinstance(doc, dict) and isinstance(doc.get("run"), dict):
        limit = doc["run"].get("virtual_time_limit")
    if isinstance(limit, str):
        check_run_stop_within_limit(path, lines, project, limit)


def check_run_stop_within_limit(trace_path: Path, lines: list[str], owner: Path, limit: str) -> None:
    """期望 trace 的 run_stop 必须落在 run.virtual_time_limit 上。

    例外：`run_stop.reason == "fault"` 且 `virtual_t_us == 0` 表示「装载阶段就失败了」，
    不可能跑满上限（docs/19§5）。这种情形单独判定，不放过也不误报。
    """
    m = re.fullmatch(r"(\d+)(us|ms|s)", limit.strip())
    if not m:
        fail(owner, f"run.virtual_time_limit 单位无法识别：{limit!r}（应为 us/ms/s）")
        return
    expected_us = int(m.group(1)) * {"us": 1, "ms": 1000, "s": 1_000_000}[m.group(2)]
    stops = [json.loads(l) for l in lines if l.strip()]
    stops = [e for e in stops if e.get("kind") == "run_stop"]
    if not require(bool(stops), trace_path, "期望 trace 缺少 run_stop 事件"):
        return
    for ev in stops:
        got = ev.get("virtual_t_us", ev.get("t_us"))
        reason = ev.get("reason")
        # 提前停止的三类都不该"跑满上限"：
        #   fault / peripheral_access / breakpoint → 固件在边界处停下（这是正常行为）
        # 只有"跑满到时间上限"或"预算用尽"才要求落在上限之后。
        if reason in ("fault", "peripheral_access", "breakpoint"):
            require(
                got <= expected_us,
                trace_path,
                f"run_stop 落在 t_us={got}，已超过 virtual_time_limit={limit}",
            )
            ok(f"提前停止（{reason}）于 t_us={got}，豁免『跑满上限』要求：{rel(trace_path)}")
            continue
        # 「时间上限」的语义是**到达或跨过即停**，所以 t_us 可以略大于上限
        # （不超过一个时间量化步长）。真正的缺陷是"远未到上限就停"或"早于上限就宣称到限"。
        # 上限本身要求精确记账：`run_image` 逐条累加周期，跨过上限即停。
        if reason == "virtual_time_limit":
            require(
                expected_us <= got <= expected_us + 2,
                trace_path,
                f"virtual_time_limit 应落在 [{expected_us}, {expected_us + 2}]us，"
                f"实际 t_us={got}（{rel(trace_path)}）",
            )
            ok(f"到达时间上限：t_us={got}（上限 {expected_us}us）")
            continue
        require(
            got == expected_us,
            trace_path,
            f"run_stop 落在 t_us={got}，与 {rel(owner)} 的 virtual_time_limit={limit}"
            f"（={expected_us}us）不一致",
        )


def check_e2e_case(case_path: Path, known_components: set[str], seen_ids: set[str]) -> None:
    """固件 E2E 用例的结构与自洽性（docs/19-固件E2E测试分类.md§4/§5）。

    只检查"用例说得清楚且对得上"：字段齐、镜像哈希匹配、注入点是闭集、
    期望 trace 与运行上限自洽、目录里不放源码。**不检查用例数量是否够** ——
    九类覆盖率由 docs/19§7 的 CI 报告负责，脚本不假装能判断"测得够不够"。
    """
    global checked
    checked += 1
    case_dir = case_path.parent
    doc = load_yaml(case_path)
    if not isinstance(doc, dict):
        return
    require(doc.get("schema_version") == "1.0", case_path, "schema_version 必须是 1.0")

    case = doc.get("case")
    if not require(isinstance(case, dict), case_path, "缺少 case 段"):
        return
    cid = case.get("id")
    require(isinstance(cid, str) and bool(cid), case_path, "case.id 缺失")
    if isinstance(cid, str):
        require(cid not in seen_ids, case_path, f"case.id 重复：{cid}")
        seen_ids.add(cid)
        require(bool(re.match(r"^t[1-9]\.", cid)), case_path,
                f"case.id 应以 t1.–t9. 开头（对应 docs/19§3 的九类）：{cid!r}")
    require(case.get("class") in E2E_CLASSES, case_path, f"case.class 非法：{case.get('class')!r}")
    require(bool(case.get("intent")), case_path,
            "case.intent 缺失：每一行都要能回答『这条守的是哪个契约』，否则评审无法判断是否重复")

    # 镜像与哈希
    fw = doc.get("firmware")
    if require(isinstance(fw, dict), case_path, "缺少 firmware 段"):
        img = fw.get("image")
        if require(isinstance(img, str) and bool(img), case_path, "firmware.image 缺失"):
            img_path = (case_dir / img).resolve()
            if require(img_path.exists(), case_path, f"镜像不存在：{img}"):
                digest = hashlib.sha256(img_path.read_bytes()).hexdigest()
                require(digest == fw.get("sha256"), case_path,
                        f"镜像哈希与 firmware.sha256 不符（实际 {digest}）——固件变更必须显式登记")

    # 夹具完整性：Intel HEX 的校验和必须自洽。
    # 这一条是补上来的 —— 设计期真的写出过一个校验和算错的 hex（漏算了长度与地址字节），
    # 而当时所有门禁都是绿的：门禁不认识夹具内容，就等于没检查夹具。
    if isinstance(fw, dict) and isinstance(fw.get("image"), str) and fw["image"].endswith(".hex"):
        img_path = (case_dir / fw["image"]).resolve()
        if img_path.exists():
            for lineno, line in enumerate(img_path.read_text(encoding="utf-8").splitlines(), 1):
                if not line.strip():
                    continue
                if not require(line.startswith(":"), img_path, f"第 {lineno} 行不是 Intel HEX 记录"):
                    break
                try:
                    raw = bytes.fromhex(line[1:])
                except ValueError:
                    fail(img_path, f"第 {lineno} 行不是合法十六进制")
                    continue
                require(sum(raw) & 0xFF == 0, img_path,
                        f"第 {lineno} 行校验和不符（sum&0xFF={sum(raw) & 0xFF}，应为 0）：{line}")

    # 网络与配置
    circuit = doc.get("circuit")
    if require(isinstance(circuit, dict), case_path, "缺少 circuit 段"):
        net = circuit.get("netlist")
        if require(isinstance(net, str) and bool(net), case_path, "circuit.netlist 缺失"):
            require((case_dir / net).resolve().exists(), case_path, f"网表不存在：{net}")
        require(isinstance(circuit.get("config"), dict), case_path, "circuit.config 缺失（内联的 yz.toml 片段）")

    # 注入点必须是闭集，且每条注入都要能被 trace 记录（docs/19§5.1）
    inject = doc.get("inject")
    if require(isinstance(inject, list), case_path, "inject 必须是列表（可为空）"):
        for item in inject:
            if not isinstance(item, dict):
                fail(case_path, "inject 项必须是映射")
                continue
            kind = item.get("kind")
            require(kind in E2E_INJECT_KINDS, case_path,
                    f"inject.kind 不在闭集内：{kind!r}（可用：{sorted(E2E_INJECT_KINDS)}）")

    # 运行参数与期望产物
    run = doc.get("run")
    if require(isinstance(run, dict), case_path, "缺少 run 段"):
        require(isinstance(run.get("virtual_time_limit"), str), case_path,
                "run.virtual_time_limit 缺失（期望 trace 的 run_stop 要与它一致）")
        require("seed" in run, case_path, "run.seed 缺失：没有种子的 E2E 用例不可复现（E-Y3601）")
    expect = doc.get("expect")
    if require(isinstance(expect, dict), case_path, "缺少 expect 段"):
        assert_file = expect.get("assert")
        if require(isinstance(assert_file, str) and bool(assert_file), case_path, "expect.assert 缺失"):
            ap = (case_dir / assert_file).resolve()
            if require(ap.exists(), case_path, f"断言文件不存在：{assert_file}"):
                adoc = load_yaml(ap)
                if isinstance(adoc, dict) and isinstance(adoc.get("test"), dict):
                    require(adoc["test"].get("level") == "firmware_e2e", ap,
                            "E2E 用例的断言必须是 level: firmware_e2e（见 spec/schema/circuit-test.schema.json）")
        trace_file = expect.get("trace")
        if require(isinstance(trace_file, str) and bool(trace_file), case_path, "expect.trace 缺失"):
            tp = (case_dir / trace_file).resolve()
            if require(tp.exists(), case_path, f"期望 trace 不存在：{trace_file}"):
                check_trace_example(tp)
                if isinstance(run, dict) and isinstance(run.get("virtual_time_limit"), str):
                    lines = tp.read_text(encoding="utf-8").splitlines()
                    check_run_stop_within_limit(tp, lines, case_path, run["virtual_time_limit"])

    # 目录里不放源码：zhul-simulation的输入契约是产物；源码只允许以 provenance/src.mk 形式说明来源
    for src in case_dir.rglob("*.c"):
        fail(case_path, f"用例目录内不得放源码：{src.name}（请把编译方式写进 src.mk 或 firmware.provenance）")


def check_e2e_cases(known_components: set[str]) -> int:
    seen_ids: set[str] = set()
    cases = sorted(TESTS_E2E.glob("*/case.yaml"))
    if not cases:
        print(f"警告：{rel(TESTS_E2E)} 下没有任何 E2E 用例（九类覆盖见 docs/19§7）")
    for path in cases:
        check_e2e_case(path, known_components, seen_ids)
    return len(cases)


def main() -> int:
    check_schemas()

    known: dict[str, dict] = {}
    comp_files = sorted(COMPONENTS.rglob("component.yaml")) + sorted(MODELS_MCU.rglob("component.yaml"))
    require(bool(comp_files), COMPONENTS, "components/ 与 models/mcu/ 下都没有找到 component.yaml")
    # 目录即分类：components/ 下不允许出现 category: mcu 的包
    for path in sorted(COMPONENTS.rglob("component.yaml")):
        probe = load_yaml(path)
        cat = (probe or {}).get("component", {}).get("category") if isinstance(probe, dict) else None
        require(cat != "mcu", path, "MCU 型号包必须放 models/mcu/ 而不是 components/（型号不是电路元件）")
    for path in comp_files:
        info = check_component(path)
        if info and info.get("id"):
            if info["id"] in known:
                fail(path, f"元器件 id 重复：{info['id']}")
            known[info["id"]] = info

    # 用元器件包内的引脚集合校验 symbol；用文件类型分派校验其余描述文件
    for path in comp_files:
        info = next((v for v in known.values() if v["path"] == path), None)
        pins = info["pin_ids"] if info else None
        for sym in sorted((path.parent / "symbols").glob("*.yaml")):
            check_symbol(sym, pins)
        for fp in sorted((path.parent / "footprints").glob("*.yaml")):
            check_footprint(fp)
        for vw in sorted((path.parent / "views").glob("*.yaml")):
            check_view(vw)
        for md in sorted((path.parent / "models").glob("*.yaml")):
            check_model(md)

    # 每个元器件至少要有一条测试用例
    for cid, info in known.items():
        pkg_tests = list(info["path"].parent.glob("tests/*.yaml"))
        require(bool(pkg_tests), info["path"], f"元器件 {cid} 没有任何测试用例（tests/*.yaml）")
    # 代码型元器件必须给出模型目录
    for cid, info in known.items():
        if info["model_type"] == "code":
            model_dir = info["path"].parent / "model"
            require(model_dir.exists(), info["path"], f"代码型元器件 {cid} 缺少 model/ 目录")

    mcu_components.update(i["id"] for i in known.values() if i.get("category") == "mcu")
    for cid, info in known.items():
        if info.get("category") == "mcu":
            # 型号包必须给出 model/mcu.yaml（契约见 spec/schema/mcu-model.schema.json）
            mcu_model = info["path"].parent / "model" / "mcu.yaml"
            require(mcu_model.exists(), info["path"],
                    f"MCU 型号 {cid} 缺少 model/mcu.yaml（型号专属字段的契约见 spec/schema/mcu-model.schema.json）")

    known_ids = set(known.keys())
    for path in sorted(TESTS_CIRCUIT.glob("*.yaml")):
        check_circuit_test(path, known_ids)
    for path in sorted(TESTS_CIRCUIT.glob("*.jsonl")):
        check_trace_example(path)
    e2e_cases = check_e2e_cases(known_ids)

    print(f"zhul-simulation spec 校验：检查了 {checked} 个文件，{len(known)} 个包"
          f"（元器件 {len(known) - len(mcu_components)} + MCU 型号 {len(mcu_components)}）"
          f"，E2E 用例 {e2e_cases} 条")
    if errors:
        print(f"失败 {len(errors)} 项：")
        for e in errors:
            print(f"  ✗ {e}")
        return 1
    print("全部通过")
    return 0


if __name__ == "__main__":
    sys.exit(main())
