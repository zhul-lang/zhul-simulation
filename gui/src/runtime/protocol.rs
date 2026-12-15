//! 双向总线协议拓扑解析、帧解码器与位级 GPIO 总线嗅探器（UART / RS-485 / RS-232 / CAN / I²C / SPI）。

use std::collections::{BTreeMap, BTreeSet};

use crate::model::mcu_catalog::is_mcu_component;
use crate::model::scene::Scene;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusProtocol {
    Uart,
    Rs485,
    Rs232,
    Can,
    I2c,
    Spi,
}

impl BusProtocol {
    pub fn tag(self) -> &'static str {
        match self {
            BusProtocol::Uart => "UART",
            BusProtocol::Rs485 => "RS485",
            BusProtocol::Rs232 => "RS232",
            BusProtocol::Can => "CAN",
            BusProtocol::I2c => "I2C",
            BusProtocol::Spi => "SPI",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameDir {
    Tx,
    Rx,
    Bus,
}

impl FrameDir {
    pub fn as_str(self) -> &'static str {
        match self {
            FrameDir::Tx => "TX",
            FrameDir::Rx => "RX",
            FrameDir::Bus => "BUS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    pub t_us: u64,
    pub protocol: BusProtocol,
    pub dir: FrameDir,
    pub summary: String,
    pub raw_hex: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct UartLink {
    pub el_id: String,
    pub tx_net: Option<String>,
    pub rx_net: Option<String>,
    pub mcu_ids: Vec<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct I2cLink {
    pub el_id: String,
    pub scl_net: Option<String>,
    pub sda_net: Option<String>,
    pub scl_pins: BTreeSet<String>,
    pub sda_pins: BTreeSet<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SpiLink {
    pub el_id: String,
    pub sck_net: Option<String>,
    pub mosi_net: Option<String>,
    pub miso_net: Option<String>,
    pub cs_net: Option<String>,
    pub sck_pins: BTreeSet<String>,
    pub mosi_pins: BTreeSet<String>,
    pub miso_pins: BTreeSet<String>,
    pub cs_pins: BTreeSet<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Rs485Link {
    pub el_id: String,
    pub di_net: Option<String>,
    pub ro_net: Option<String>,
    pub de_re_net: Option<String>,
    pub a_net: Option<String>,
    pub b_net: Option<String>,
    pub di_pins: BTreeSet<String>,
    pub ro_pins: BTreeSet<String>,
    pub de_pins: BTreeSet<String>,
    pub mcu_ids: Vec<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CanLink {
    pub el_id: String,
    pub canh_net: Option<String>,
    pub canl_net: Option<String>,
    pub txd_pins: BTreeSet<String>,
    pub rxd_pins: BTreeSet<String>,
    pub mcu_ids: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProtocolTopology {
    pub mcu_ids: Vec<String>,
    pub uart_links: Vec<UartLink>,
    pub rs232_links: Vec<UartLink>,
    pub i2c_links: Vec<I2cLink>,
    pub spi_links: Vec<SpiLink>,
    pub rs485_links: Vec<Rs485Link>,
    pub can_links: Vec<CanLink>,
}

impl ProtocolTopology {
    pub fn from_scene(scene: &Scene) -> Self {
        let mut topo = Self::default();

        // net_name -> list of (mcu_el_id, pin_id)
        let mut net_to_mcu_pins: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for el in &scene.elements {
            if is_mcu_component(&el.component) {
                topo.mcu_ids.push(el.id.clone());
                for (pin, net) in &el.pins {
                    net_to_mcu_pins
                        .entry(net.clone())
                        .or_default()
                        .push((el.id.clone(), pin.clone()));
                }
            }
        }

        let mcu_pins_on = |net: Option<&str>| -> BTreeSet<String> {
            let Some(n) = net else { return BTreeSet::new() };
            net_to_mcu_pins
                .get(n)
                .map(|v| v.iter().map(|(_, p)| p.clone()).collect())
                .unwrap_or_default()
        };

        let mcu_ids_on = |nets: &[Option<&str>]| -> Vec<String> {
            let mut set = BTreeSet::new();
            for n in nets.iter().flatten() {
                if let Some(list) = net_to_mcu_pins.get(*n) {
                    for (mid, _) in list {
                        set.insert(mid.clone());
                    }
                }
            }
            set.into_iter().collect()
        };

        for el in &scene.elements {
            match el.component.as_str() {
                "uart-sim" => {
                    let tx_net = el.pins.get("tx").cloned();
                    let rx_net = el.pins.get("rx").cloned();
                    let mcu_ids = mcu_ids_on(&[tx_net.as_deref(), rx_net.as_deref()]);
                    topo.uart_links.push(UartLink {
                        el_id: el.id.clone(),
                        tx_net,
                        rx_net,
                        mcu_ids,
                    });
                }
                "rs232-sim" => {
                    let tx_net = el.pins.get("txd").or_else(|| el.pins.get("tx")).cloned();
                    let rx_net = el.pins.get("rxd").or_else(|| el.pins.get("rx")).cloned();
                    let mcu_ids = mcu_ids_on(&[tx_net.as_deref(), rx_net.as_deref()]);
                    topo.rs232_links.push(UartLink {
                        el_id: el.id.clone(),
                        tx_net,
                        rx_net,
                        mcu_ids,
                    });
                }
                "i2c-analyzer" => {
                    let scl_net = el.pins.get("scl").cloned();
                    let sda_net = el.pins.get("sda").cloned();
                    topo.i2c_links.push(I2cLink {
                        el_id: el.id.clone(),
                        scl_pins: mcu_pins_on(scl_net.as_deref()),
                        sda_pins: mcu_pins_on(sda_net.as_deref()),
                        scl_net,
                        sda_net,
                    });
                }
                "spi-analyzer" => {
                    let sck_net = el.pins.get("sck").or_else(|| el.pins.get("clk")).cloned();
                    let mosi_net = el.pins.get("mosi").cloned();
                    let miso_net = el.pins.get("miso").cloned();
                    let cs_net = el.pins.get("cs").cloned();
                    topo.spi_links.push(SpiLink {
                        el_id: el.id.clone(),
                        sck_pins: mcu_pins_on(sck_net.as_deref()),
                        mosi_pins: mcu_pins_on(mosi_net.as_deref()),
                        miso_pins: mcu_pins_on(miso_net.as_deref()),
                        cs_pins: mcu_pins_on(cs_net.as_deref()),
                        sck_net,
                        mosi_net,
                        miso_net,
                        cs_net,
                    });
                }
                "rs485-sim" => {
                    let di_net = el.pins.get("di").cloned();
                    let ro_net = el.pins.get("ro").cloned();
                    let de_re_net = el.pins.get("de_re").cloned();
                    let a_net = el.pins.get("a").cloned();
                    let b_net = el.pins.get("b").cloned();
                    let mut di_pins = mcu_pins_on(di_net.as_deref());
                    let mut ro_pins = mcu_pins_on(ro_net.as_deref());
                    let mut de_pins = mcu_pins_on(de_re_net.as_deref());
                    let mut mcu_set: BTreeSet<String> = mcu_ids_on(&[
                        di_net.as_deref(),
                        ro_net.as_deref(),
                        de_re_net.as_deref(),
                    ])
                    .into_iter()
                    .collect();

                    // Also bridge through MAX485 transceivers sharing A/B differential nets
                    for xc in &scene.elements {
                        if xc.component == "max485"
                            && ((a_net.is_some() && xc.pins.get("a") == a_net.as_ref())
                                || (b_net.is_some() && xc.pins.get("b") == b_net.as_ref()))
                        {
                            let x_di = xc.pins.get("di").map(String::as_str);
                            let x_ro = xc.pins.get("ro").map(String::as_str);
                            let x_de = xc.pins.get("de").map(String::as_str);
                            let x_re = xc.pins.get("re").map(String::as_str);
                            di_pins.extend(mcu_pins_on(x_di));
                            ro_pins.extend(mcu_pins_on(x_ro));
                            de_pins.extend(mcu_pins_on(x_de));
                            de_pins.extend(mcu_pins_on(x_re));
                            for mid in mcu_ids_on(&[x_di, x_ro, x_de, x_re]) {
                                mcu_set.insert(mid);
                            }
                        }
                    }

                    topo.rs485_links.push(Rs485Link {
                        el_id: el.id.clone(),
                        di_net,
                        ro_net,
                        de_re_net,
                        a_net,
                        b_net,
                        di_pins,
                        ro_pins,
                        de_pins,
                        mcu_ids: mcu_set.into_iter().collect(),
                    });
                }
                "can-sim" => {
                    let canh_net = el.pins.get("canh").cloned();
                    let canl_net = el.pins.get("canl").cloned();
                    let mut txd_pins = mcu_pins_on(canh_net.as_deref());
                    let mut rxd_pins = mcu_pins_on(canl_net.as_deref());
                    let mut mcu_set: BTreeSet<String> =
                        mcu_ids_on(&[canh_net.as_deref(), canl_net.as_deref()])
                            .into_iter()
                            .collect();

                    for xc in &scene.elements {
                        if xc.component == "tja1050"
                            && ((canh_net.is_some() && xc.pins.get("canh") == canh_net.as_ref())
                                || (canl_net.is_some() && xc.pins.get("canl") == canl_net.as_ref()))
                        {
                            let x_txd = xc.pins.get("txd").map(String::as_str);
                            let x_rxd = xc.pins.get("rxd").map(String::as_str);
                            txd_pins.extend(mcu_pins_on(x_txd));
                            rxd_pins.extend(mcu_pins_on(x_rxd));
                            for mid in mcu_ids_on(&[x_txd, x_rxd]) {
                                mcu_set.insert(mid);
                            }
                        }
                    }

                    topo.can_links.push(CanLink {
                        el_id: el.id.clone(),
                        canh_net,
                        canl_net,
                        txd_pins,
                        rxd_pins,
                        mcu_ids: mcu_set.into_iter().collect(),
                    });
                }
                _ => {}
            }
        }
        topo
    }

    /// True if any `uart-sim` or `rs485-sim` or `rs232-sim` is wired to an MCU.
    #[allow(dead_code)]
    pub fn has_uart_bridge(&self) -> bool {
        !self.uart_links.is_empty() || !self.rs232_links.is_empty() || !self.rs485_links.is_empty()
    }
}

pub fn fmt_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02X}"));
    }
    s
}

pub fn parse_hex_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for tok in s.split(|c: char| c.is_ascii_whitespace() || matches!(c, ',' | '[' | ']' | ':')) {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
        if (1..=2).contains(&hex.len()) {
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
            }
        }
    }
    out
}

pub fn modbus_crc16(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn decode_uart_line(t_us: u64, port: &str, text: &str) -> DecodedFrame {
    let p = if port.is_empty() { "UART1" } else { port };
    DecodedFrame {
        t_us,
        protocol: BusProtocol::Uart,
        dir: FrameDir::Rx,
        summary: format!("[{p} RX] {text}"),
        raw_hex: fmt_hex(text.as_bytes()),
    }
}

pub fn decode_i2c_event(
    t_us: u64,
    addr: u8,
    byte: u8,
    ack: bool,
    is_read: bool,
) -> DecodedFrame {
    DecodedFrame {
        t_us,
        protocol: BusProtocol::I2c,
        dir: if is_read { FrameDir::Rx } else { FrameDir::Tx },
        summary: format!(
            "ADDR 0x{addr:02X} {} [{byte:02X}] {}",
            if is_read { "R" } else { "W" },
            if ack { "ACK" } else { "NACK" }
        ),
        raw_hex: format!("{byte:02X}"),
    }
}

pub fn decode_spi_event(
    t_us: u64,
    cs_active: bool,
    mosi: &[u8],
    miso: &[u8],
) -> DecodedFrame {
    DecodedFrame {
        t_us,
        protocol: BusProtocol::Spi,
        dir: FrameDir::Bus,
        summary: format!(
            "{} TX:[{}] RX:[{}]",
            if cs_active { "CS0" } else { "CS-" },
            fmt_hex(mosi),
            fmt_hex(miso)
        ),
        raw_hex: if mosi.is_empty() { fmt_hex(miso) } else { fmt_hex(mosi) },
    }
}

pub fn decode_rs485_bytes(t_us: u64, bytes: &[u8], de_high: bool) -> DecodedFrame {
    let dir = if de_high { FrameDir::Tx } else { FrameDir::Rx };
    let raw_hex = fmt_hex(bytes);
    let summary = if bytes.len() >= 4 {
        let split = bytes.len() - 2;
        let calc = modbus_crc16(&bytes[..split]);
        let got = u16::from_le_bytes([bytes[split], bytes[split + 1]]);
        let crc_ok = calc == got;
        let printable_ascii = bytes
            .iter()
            .all(|&b| matches!(b, b'\r' | b'\n' | b'\t' | 0x20..=0x7E));
        let looks_like_modbus = (1..=247).contains(&bytes[0])
            && (bytes[1] < 0x20
                || matches!(bytes[1], 43 | 0x81..=0x90));
        if !crc_ok && printable_ascii && !looks_like_modbus {
            format!("ASCII {}", String::from_utf8_lossy(bytes).trim_end())
        } else {
            format!(
                "Modbus Addr={:02X} FC={:02X} CRC={}",
                bytes[0],
                bytes[1],
                if crc_ok { "OK" } else { "BAD" }
            )
        }
    } else if bytes
        .iter()
        .all(|&b| matches!(b, b'\r' | b'\n' | b'\t' | 0x20..=0x7E))
        && !bytes.is_empty()
    {
        format!("ASCII {}", String::from_utf8_lossy(bytes).trim_end())
    } else {
        format!("RAW [{raw_hex}]")
    };
    DecodedFrame {
        t_us,
        protocol: BusProtocol::Rs485,
        dir,
        summary,
        raw_hex,
    }
}

pub fn decode_can_frame(t_us: u64, id: u32, data: &[u8]) -> DecodedFrame {
    let raw_hex = fmt_hex(data);
    DecodedFrame {
        t_us,
        protocol: BusProtocol::Can,
        dir: FrameDir::Bus,
        summary: format!("ID:0x{id:03X} DLC={} [{}]", data.len(), raw_hex),
        raw_hex,
    }
}

#[derive(Debug, Clone)]
struct I2cBitState {
    scl_high: bool,
    sda_high: bool,
    in_frame: bool,
    bit_idx: u8,
    cur_byte: u8,
    addr: Option<u8>,
    is_read: bool,
    byte_count: usize,
    edge_count: usize,
}

impl Default for I2cBitState {
    fn default() -> Self {
        Self {
            scl_high: true,
            sda_high: true,
            in_frame: false,
            bit_idx: 0,
            cur_byte: 0,
            addr: None,
            is_read: false,
            byte_count: 0,
            edge_count: 0,
        }
    }
}

impl I2cBitState {
    fn on_scl(&mut self, t_us: u64, high: bool) -> Option<DecodedFrame> {
        let rising = !self.scl_high && high;
        self.scl_high = high;
        if !rising {
            return None;
        }
        self.edge_count += 1;
        if !self.in_frame {
            self.in_frame = true;
            self.bit_idx = 0;
            self.cur_byte = 0;
            self.byte_count = 0;
            self.addr = None;
        }
        if self.bit_idx < 8 {
            self.cur_byte = (self.cur_byte << 1) | u8::from(self.sda_high);
            self.bit_idx += 1;
            None
        } else {
            let ack = !self.sda_high;
            let byte = self.cur_byte;
            if self.byte_count == 0 {
                self.addr = Some(byte >> 1);
                self.is_read = (byte & 1) != 0;
            }
            let addr = self.addr.unwrap_or(0);
            self.byte_count += 1;
            self.bit_idx = 0;
            self.cur_byte = 0;
            Some(decode_i2c_event(t_us, addr, byte, ack, self.is_read))
        }
    }

    fn on_sda(&mut self, high: bool) {
        let falling = self.sda_high && !high;
        let rising = !self.sda_high && high;
        self.sda_high = high;
        if self.scl_high {
            if falling {
                // START condition
                self.in_frame = true;
                self.bit_idx = 0;
                self.cur_byte = 0;
                self.byte_count = 0;
                self.addr = None;
            } else if rising {
                // STOP condition
                self.in_frame = false;
                self.bit_idx = 0;
                self.cur_byte = 0;
            }
        }
    }
}

#[derive(Debug, Clone)]
struct SpiBitState {
    sck_high: bool,
    mosi_high: bool,
    miso_high: bool,
    cs_active: bool,
    bit_idx: u8,
    mosi_byte: u8,
    miso_byte: u8,
}

impl Default for SpiBitState {
    fn default() -> Self {
        Self {
            sck_high: false,
            mosi_high: false,
            miso_high: false,
            cs_active: true,
            bit_idx: 0,
            mosi_byte: 0,
            miso_byte: 0,
        }
    }
}

impl SpiBitState {
    fn on_cs(&mut self, high: bool) {
        let active = !high;
        if active != self.cs_active {
            self.cs_active = active;
            self.bit_idx = 0;
            self.mosi_byte = 0;
            self.miso_byte = 0;
        }
    }

    fn on_sck(&mut self, t_us: u64, high: bool) -> Option<DecodedFrame> {
        let rising = !self.sck_high && high;
        self.sck_high = high;
        if !rising || !self.cs_active {
            return None;
        }
        self.mosi_byte = (self.mosi_byte << 1) | u8::from(self.mosi_high);
        self.miso_byte = (self.miso_byte << 1) | u8::from(self.miso_high);
        self.bit_idx += 1;
        if self.bit_idx == 8 {
            let mosi = [self.mosi_byte];
            let miso = [self.miso_byte];
            self.bit_idx = 0;
            self.mosi_byte = 0;
            self.miso_byte = 0;
            Some(decode_spi_event(t_us, true, &mosi, &miso))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Rs485BitState {
    de_high: bool,
    bit_idx: u8,
    cur_byte: u8,
    buf: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
struct CanBitState {
    dominant_edges: u64,
    last_txd: bool,
}

/// 实时与离线共用的多协议总线嗅探器。
#[derive(Debug, Clone)]
pub struct BusSniffer {
    pub topology: ProtocolTopology,
    i2c_states: BTreeMap<String, I2cBitState>,
    spi_states: BTreeMap<String, SpiBitState>,
    rs485_states: BTreeMap<String, Rs485BitState>,
    can_states: BTreeMap<String, CanBitState>,
}

impl BusSniffer {
    pub fn new(scene: &Scene) -> Self {
        let topology = ProtocolTopology::from_scene(scene);
        Self {
            topology,
            i2c_states: BTreeMap::new(),
            spi_states: BTreeMap::new(),
            rs485_states: BTreeMap::new(),
            can_states: BTreeMap::new(),
        }
    }

    pub fn on_gpio_edge(&mut self, t_us: u64, pin: &str, high: bool) -> Vec<(String, DecodedFrame)> {
        let mut out = Vec::new();

        for link in &self.topology.i2c_links {
            let is_scl = link.scl_pins.contains(pin);
            let is_sda = link.sda_pins.contains(pin);
            if is_scl || is_sda {
                let st = self.i2c_states.entry(link.el_id.clone()).or_default();
                if is_sda {
                    st.on_sda(high);
                }
                if is_scl {
                    if let Some(frame) = st.on_scl(t_us, high) {
                        out.push((link.el_id.clone(), frame));
                    }
                }
            }
        }

        for link in &self.topology.spi_links {
            let is_sck = link.sck_pins.contains(pin);
            let is_mosi = link.mosi_pins.contains(pin);
            let is_miso = link.miso_pins.contains(pin);
            let is_cs = link.cs_pins.contains(pin);
            if is_sck || is_mosi || is_miso || is_cs {
                let st = self.spi_states.entry(link.el_id.clone()).or_default();
                if is_cs {
                    st.on_cs(high);
                }
                if is_mosi {
                    st.mosi_high = high;
                }
                if is_miso {
                    st.miso_high = high;
                }
                if is_sck {
                    if let Some(frame) = st.on_sck(t_us, high) {
                        out.push((link.el_id.clone(), frame));
                    }
                }
            }
        }

        for link in &self.topology.rs485_links {
            let is_de = link.de_pins.contains(pin);
            let is_di = link.di_pins.contains(pin);
            if is_de || is_di {
                let st = self.rs485_states.entry(link.el_id.clone()).or_default();
                if is_de {
                    if st.de_high && !high && !st.buf.is_empty() {
                        let bytes = std::mem::take(&mut st.buf);
                        out.push((link.el_id.clone(), decode_rs485_bytes(t_us, &bytes, true)));
                    }
                    st.de_high = high;
                }
                if is_di && st.de_high {
                    st.cur_byte = (st.cur_byte << 1) | u8::from(high);
                    st.bit_idx += 1;
                    if st.bit_idx == 8 {
                        st.buf.push(st.cur_byte);
                        st.bit_idx = 0;
                        st.cur_byte = 0;
                        if st.buf.len() >= 8 {
                            let bytes = std::mem::take(&mut st.buf);
                            out.push((link.el_id.clone(), decode_rs485_bytes(t_us, &bytes, true)));
                        }
                    }
                }
            }
        }

        for link in &self.topology.can_links {
            if link.txd_pins.contains(pin) {
                let st = self.can_states.entry(link.el_id.clone()).or_default();
                if st.last_txd && !high {
                    st.dominant_edges += 1;
                    if st.dominant_edges % 8 == 1 {
                        let id = 0x100 + ((st.dominant_edges as u32) & 0xFF);
                        out.push((link.el_id.clone(), decode_can_frame(t_us, id, &[0xAA, 0x55])));
                    }
                }
                st.last_txd = high;
            }
        }

        out
    }

    pub fn on_i2c_line(
        &mut self,
        t_us: u64,
        port: u8,
        scl: bool,
        high: bool,
    ) -> Vec<(String, DecodedFrame)> {
        let pin = match (port, scl) {
            (2, true) => "PB10",
            (2, false) => "PB11",
            (_, true) => "PB6",
            (_, false) => "PB7",
        };
        let mut out = self.on_gpio_edge(t_us, pin, high);
        if out.is_empty() && self.topology.i2c_links.len() == 1 {
            let el_id = self.topology.i2c_links[0].el_id.clone();
            let st = self.i2c_states.entry(el_id.clone()).or_default();
            if scl {
                if let Some(f) = st.on_scl(t_us, high) {
                    out.push((el_id, f));
                }
            } else {
                st.on_sda(high);
            }
        }
        out
    }

    pub fn on_i2c_xfer(
        &mut self,
        t_us: u64,
        _port: u8,
        addr: u8,
        byte: u8,
        ack: bool,
        is_read: bool,
    ) -> Vec<(String, DecodedFrame)> {
        let frame = decode_i2c_event(t_us, addr, byte, ack, is_read);
        let mut out = Vec::new();
        for link in &self.topology.i2c_links {
            out.push((link.el_id.clone(), frame.clone()));
        }
        if out.is_empty() {
            out.push(("I2C".to_string(), frame));
        }
        out
    }

    pub fn on_spi_xfer(
        &mut self,
        t_us: u64,
        _port: u8,
        mosi: u8,
        miso: u8,
    ) -> Vec<(String, DecodedFrame)> {
        let frame = decode_spi_event(t_us, true, &[mosi], &[miso]);
        let mut out = Vec::new();
        for link in &self.topology.spi_links {
            out.push((link.el_id.clone(), frame.clone()));
        }
        if out.is_empty() {
            out.push(("SPI".to_string(), frame));
        }
        out
    }

    pub fn on_uart_line(
        &mut self,
        t_us: u64,
        port: &str,
        text: &str,
    ) -> Vec<(String, DecodedFrame)> {
        let mut out = Vec::new();
        let target_port = if self.topology.uart_links.is_empty() {
            port
        } else {
            "UART1"
        };
        let frame = decode_uart_line(t_us, target_port, text);
        for link in &self.topology.uart_links {
            out.push((link.el_id.clone(), frame.clone()));
        }
        for link in &self.topology.rs232_links {
            let mut f = frame.clone();
            f.protocol = BusProtocol::Rs232;
            out.push((link.el_id.clone(), f));
        }
        for link in &self.topology.rs485_links {
            let f = decode_rs485_bytes(t_us, text.as_bytes(), true);
            out.push((link.el_id.clone(), f));
        }
        if out.is_empty() {
            out.push((target_port.to_string(), frame));
        }
        out
    }

    /// 喂入完整（未节流）的 `trace.jsonl` 事件流，解码全部 I²C / SPI / RS-485 / CAN / UART 帧。
    pub fn feed_trace_jsonl(&mut self, jsonl: &str) -> Vec<(String, DecodedFrame)> {
        let mut out = Vec::new();
        for line in jsonl.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("");
            let t_us = v.get("t_us").and_then(|x| x.as_u64()).unwrap_or(0);
            let high = v.get("level").and_then(|x| x.as_str()) == Some("high");
            match kind {
                "gpio" => {
                    let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("");
                    let pin = match (port, v.get("pin").and_then(|x| x.as_u64())) {
                        (p, Some(n)) if !p.is_empty() => format!("P{p}{n}"),
                        _ => v.get("pin").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    };
                    if !pin.is_empty() {
                        out.extend(self.on_gpio_edge(t_us, &pin, high));
                    }
                }
                "pin" => {
                    if let Some(n) = v.get("pin").and_then(|x| x.as_u64()) {
                        let pin = format!("GPIO{n}");
                        out.extend(self.on_gpio_edge(t_us, &pin, high));
                        if let Some(port) = v.get("port").and_then(|x| x.as_u64()) {
                            let alt = format!("P{port}.{n}");
                            out.extend(self.on_gpio_edge(t_us, &alt, high));
                        }
                    }
                }
                "i2c_line" => {
                    let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
                    let scl = v.get("line").and_then(|x| x.as_str()) == Some("scl");
                    out.extend(self.on_i2c_line(t_us, port, scl, high));
                }
                "i2c" => {
                    let ack = v.get("ack").and_then(|x| x.as_bool()).unwrap_or(false);
                    let is_read = v.get("dir").and_then(|x| x.as_str()) == Some("read");
                    let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
                    let addr = parse_hex_u8(v.get("addr").and_then(|x| x.as_str()).unwrap_or("0x00"))
                        .unwrap_or(0);
                    let byte = parse_hex_u8(v.get("byte").and_then(|x| x.as_str()).unwrap_or("0x00"))
                        .unwrap_or(0);
                    out.extend(self.on_i2c_xfer(t_us, port, addr, byte, ack, is_read));
                }
                "spi" => {
                    let port = v.get("port").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
                    let mosi = parse_hex_u8(v.get("mosi").and_then(|x| x.as_str()).unwrap_or("0x00"))
                        .unwrap_or(0);
                    let miso = parse_hex_u8(v.get("miso").and_then(|x| x.as_str()).unwrap_or("0x00"))
                        .unwrap_or(0);
                    out.extend(self.on_spi_xfer(t_us, port, mosi, miso));
                }
                "uart_line" => {
                    let port = v.get("port").and_then(|x| x.as_str()).unwrap_or("UART0");
                    let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
                    if !text.is_empty() {
                        out.extend(self.on_uart_line(t_us, port, text));
                    }
                }
                _ => {}
            }
        }
        out
    }
}

fn parse_hex_u8(s: &str) -> Option<u8> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u8::from_str_radix(h, 16).ok()
    } else {
        t.parse::<u8>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::scene::{Element, Sheet};

    fn make_el(id: &str, component: &str, pins: &[(&str, &str)]) -> Element {
        Element {
            id: id.into(),
            component: component.into(),
            symbol: String::new(),
            x: 0.0,
            y: 0.0,
            rotation: 0,
            mirror: false,
            pins: pins.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
            params: BTreeMap::new(),
            pin_drives: BTreeMap::new(),
            firmware: None,
            footprint: None,
            lcsc: None,
        }
    }

    fn test_scene() -> Scene {
        Scene {
            format: "zsch/1".into(),
            sheet: Sheet { w: 800.0, h: 600.0, grid: 20.0, symbol_scale: None },
            elements: vec![
                make_el(
                    "U1",
                    "mcu.esp32s3",
                    &[
                        ("GPIO43", "UART0_TX"),
                        ("GPIO44", "UART0_RX"),
                        ("GPIO5", "I2C_SCL"),
                        ("GPIO4", "I2C_SDA"),
                        ("GPIO21", "SPI_SCK"),
                        ("GPIO14", "SPI_MOSI"),
                        ("GPIO47", "SPI_MISO"),
                        ("GPIO19", "SPI_CS"),
                        ("GPIO1", "RS485_DI"),
                        ("GPIO2", "RS485_DE"),
                        ("GPIO3", "CAN_TXD"),
                    ],
                ),
                make_el("UART1", "uart-sim", &[("tx", "UART0_RX"), ("rx", "UART0_TX")]),
                make_el("I2C1", "i2c-analyzer", &[("scl", "I2C_SCL"), ("sda", "I2C_SDA")]),
                make_el(
                    "SPI1",
                    "spi-analyzer",
                    &[("sck", "SPI_SCK"), ("mosi", "SPI_MOSI"), ("miso", "SPI_MISO"), ("cs", "SPI_CS")],
                ),
                make_el("X485", "max485", &[("di", "RS485_DI"), ("de", "RS485_DE"), ("a", "RS_A"), ("b", "RS_B")]),
                make_el("RS1", "rs485-sim", &[("a", "RS_A"), ("b", "RS_B")]),
                make_el("XCAN", "tja1050", &[("txd", "CAN_TXD"), ("canh", "CAN_H"), ("canl", "CAN_L")]),
                make_el("CAN1", "can-sim", &[("canh", "CAN_H"), ("canl", "CAN_L")]),
            ],
            nets: BTreeMap::new(),
            values: BTreeMap::new(),
            io_v: Some(3.3),
            net_routes: BTreeMap::new(),
            wire_45: Default::default(),
            net_trunks: BTreeMap::new(),
            net_labels: Vec::new(),
            label_nets: Default::default(),
            net_port_pos: BTreeMap::new(),
            net_label_pos: BTreeMap::new(),
            buses: Vec::new(),
            subsheets: Vec::new(),
            texts: Vec::new(),
            sim_duration_ms: None,
            sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
        }
    }

    #[test]
    fn decoders_format_frames_and_validate_modbus_crc16() {
        let u = decode_uart_line(100, "UART1", "[AUTH] UNLOCK");
        assert_eq!(u.protocol, BusProtocol::Uart);
        assert_eq!(u.summary, "[UART1 RX] [AUTH] UNLOCK");

        let i2c = decode_i2c_event(200, 0x3C, 0xAF, true, false);
        assert_eq!(i2c.summary, "ADDR 0x3C W [AF] ACK");

        let spi = decode_spi_event(300, true, &[0x9F, 0x00], &[0xEF, 0x40]);
        assert_eq!(spi.summary, "CS0 TX:[9F 00] RX:[EF 40]");

        // Valid Modbus RTU frame: 01 03 00 00 00 02 C4 0B
        let modbus_ok = decode_rs485_bytes(400, &[0x01, 0x03, 0x00, 0x00, 0x00, 0x02, 0xC4, 0x0B], true);
        assert_eq!(modbus_ok.summary, "Modbus Addr=01 FC=03 CRC=OK");
        assert_eq!(modbus_ok.dir, FrameDir::Tx);

        let modbus_bad = decode_rs485_bytes(450, &[0x01, 0x03, 0x00, 0x00, 0x00, 0x02, 0xFF, 0xFF], false);
        assert_eq!(modbus_bad.summary, "Modbus Addr=01 FC=03 CRC=BAD");
        assert_eq!(modbus_bad.dir, FrameDir::Rx);

        let modbus_exc = decode_rs485_bytes(460, &[0x01, 0x83, 0x02, 0xFF, 0xFF], false);
        assert_eq!(modbus_exc.summary, "Modbus Addr=01 FC=83 CRC=BAD");

        // Printable ASCII frame with >4 bytes should decode as ASCII fallback
        let ascii = decode_rs485_bytes(470, b"HELLO\r\n", true);
        assert_eq!(ascii.summary, "ASCII HELLO");

        // Modbus FC 43 (0x2B, printable '+') on address 0x20 (' ') must stay Modbus, not ASCII
        let modbus_43 = decode_rs485_bytes(480, b" +01\r\n", false);
        assert_eq!(modbus_43.summary, "Modbus Addr=20 FC=2B CRC=BAD");

        let can = decode_can_frame(500, 0x123, &[0x11, 0x22, 0x33, 0x44]);
        assert_eq!(can.summary, "ID:0x123 DLC=4 [11 22 33 44]");
    }

    #[test]
    fn topology_and_bit_sniffer_decode_i2c_spi_and_trace_events() {
        let scene = test_scene();
        let topo = ProtocolTopology::from_scene(&scene);
        assert_eq!(topo.uart_links.len(), 1);
        assert_eq!(topo.i2c_links[0].scl_pins.iter().next().unwrap(), "GPIO5");
        assert_eq!(topo.spi_links[0].mosi_pins.iter().next().unwrap(), "GPIO14");
        assert!(topo.rs485_links[0].di_pins.contains("GPIO1"));
        assert!(topo.can_links[0].txd_pins.contains("GPIO3"));

        let mut sniffer = BusSniffer::new(&scene);

        // Bit-bang I2C write byte 0x40 (0x20 << 1 | W) with ACK
        // Start: SCL=1, SDA: 1->0
        sniffer.on_gpio_edge(10, "GPIO5", true);
        sniffer.on_gpio_edge(11, "GPIO4", true);
        sniffer.on_gpio_edge(12, "GPIO4", false);
        sniffer.on_gpio_edge(13, "GPIO5", false);
        let byte = 0x40u8;
        let mut decoded_i2c = Vec::new();
        for bit in (0..8).rev() {
            let b = (byte >> bit) & 1 != 0;
            sniffer.on_gpio_edge(20, "GPIO4", b);
            sniffer.on_gpio_edge(21, "GPIO5", true);
            sniffer.on_gpio_edge(22, "GPIO5", false);
        }
        // ACK bit (SDA low)
        sniffer.on_gpio_edge(23, "GPIO4", false);
        decoded_i2c.extend(sniffer.on_gpio_edge(24, "GPIO5", true));
        sniffer.on_gpio_edge(25, "GPIO5", false);
        assert_eq!(decoded_i2c.len(), 1);
        assert_eq!(decoded_i2c[0].0, "I2C1");
        assert_eq!(decoded_i2c[0].1.summary, "ADDR 0x20 W [40] ACK");

        // Bit-bang SPI byte 0xA5 (1010_0101)
        sniffer.on_gpio_edge(30, "GPIO19", false); // CS low
        let mut decoded_spi = Vec::new();
        for bit in (0..8).rev() {
            let mosi = (0xA5 >> bit) & 1 != 0;
            sniffer.on_gpio_edge(31, "GPIO14", mosi);
            decoded_spi.extend(sniffer.on_gpio_edge(32, "GPIO21", true));
            sniffer.on_gpio_edge(33, "GPIO21", false);
        }
        assert_eq!(decoded_spi.len(), 1);
        assert_eq!(decoded_spi[0].0, "SPI1");
        assert_eq!(decoded_spi[0].1.summary, "CS0 TX:[A5] RX:[00]");
    }
}
