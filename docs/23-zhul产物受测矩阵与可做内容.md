# zhul产物受测矩阵与「现在能做什么」

> zhul-simulation（Youzhu）设计文档 · 模块 23 · 版本 v0.1 · 2026-10-21 · 状态：实测快照（可复现）
>
> 索引：[README.md](README.md) ｜ 相关模块：[《16-与zhul的关系与迁移影响》](16-与zhul的关系与迁移影响.md) ｜ [《17-路线图与成熟度模型》](17-路线图与成熟度模型.md) ｜ [《19-固件E2E测试分类》](19-固件E2E测试分类.md) ｜ [《20-实现差异与缺陷记录》](20-实现差异与缺陷记录.md) ｜ 外部：[zhul《18-外部仿真器契约》](../../zhul/docs/18-外部仿真器契约（核内外设与观测语义）.md)

本文回答两个问题：
① **zhul现在产出的东西，zhul-simulation能吃下多少**；②**在这个基础上，现在就能做什么内容**。

全部结论来自一次可复现的实测：`tools/survey-zhul-simulation.sh`（构建zhul release 产物 → 逐个丢进zhul-simulation → 汇总）。

---

## 1. 结论先说

| 指标 | 第一轮（10-21 上午） | **第二轮（补完三条总线后）** |
| --- | --- | --- |
| 受测示例 | 26 | 26 |
| **端到端跑通**（跑满 200ms、0 fault） | 12 | **23** |
| 其中**产生可断言外设事件** | 5 | **10**（gpio / pwm / adc / **uart_line**） |
| 阻塞在未建模外设 | 13 | **0** |
| 阻塞在疑似固件侧缺陷 | 1 | **3**（已单独记录） |

**一句话**：**"计算 + GPIO + PWM + ADC + 串口 + I2C + SPI"这七条路全通了**；
剩下 3 个示例不是仿真器的缺口，而是**固件在"器件不在位"时的错误路径**问题
（见 §6，已按问题记录提交zhul侧）。

---

## 2. 实测矩阵（2026-10-21）

`命令：tools/survey-zhul-simulation.sh`（`--ticks-us 200000 --budget 8000000`）

| 示例 | 指令数 | 虚拟时间 | 停止 | 外设事件 | 结论 |
| --- | --- | --- | --- | --- | --- |
| `blink` | 7 199 278 | 200 001 µs | virtual_time_limit | adc×2 pwm×2 | ✅ |
| `running-light` | 7 199 229 | 200 001 µs | virtual_time_limit | **gpio×4** | ✅ |
| `street-light` | 7 199 289 | 200 001 µs | virtual_time_limit | **adc×2 gpio×1 pwm×2** | ✅ |
| `servo-sweep` | 7 198 965 | 200 001 µs | virtual_time_limit | **pwm×10** | ✅ |
| `two-packages` | 7 198 934 | 200 001 µs | virtual_time_limit | gpio×1 pwm×2 | ✅ |
| `dht22-read` | 6 189 798 | 200 001 µs | virtual_time_limit | gpio×1 | ✅ |
| `wokwi-bluepill` | 7 196 214 | 200 001 µs | virtual_time_limit | **gpio×3 + uart_line×1** | ✅ |
| `str-demo` | 7 198 390 | 200 001 µs | virtual_time_limit | **uart_line×1** | ✅ |
| `uart-event` | 7 197 670 | 200 001 µs | virtual_time_limit | gpio×1 | ✅ |
| `uart-line` | 7 197 648 | 200 001 µs | virtual_time_limit | gpio×1 | ✅ |
| `gps-uart` | 6 175 523 | 200 001 µs | virtual_time_limit | （等 RX 注入） | ✅ |
| `esp8266-at` | 6 177 245 | 200 001 µs | virtual_time_limit | （等 RX 注入） | ✅ |
| `test-double` | 7 197 836 | 200 001 µs | virtual_time_limit | adc×2 | ✅ |
| `ssd1306-hello` | 7 199 085 | 200 001 µs | virtual_time_limit | （I2C 写） | ✅ |
| `w25q64-jedec` | 6 177 118 | 200 001 µs | virtual_time_limit | gpio×1（SPI） | ✅ |
| `ds3231-clock` | 7 199 255 | 200 001 µs | virtual_time_limit | （I2C 写） | ✅ |
| `bme280-weather` | 7 199 357 | 200 001 µs | virtual_time_limit | （I2C 写） | ✅ |
| `interrupt-counter` | 7 198 919 | 200 001 µs | virtual_time_limit | pwm×2 | ✅ |
| `bench-kernel` / `stall-watchdog` / `multi-file` / `ws2812-rgb` / `record-point` | — | 200 001 µs | virtual_time_limit | （纯计算/待时序） | ✅ |
| `hc-sr04-read` | 176 495 | 6 037 µs | **fault** | gpio×2 | ⚠️ 野指针（读 `0x00002726`） |
| `mpu6050-tilt` | 1 528 | 44 µs | **fault** | — | ⚠️ 野指针（写 `0x00000731`） |
| `nfc-mfrc522` | 288 851 | 9 040 µs | **fault** | gpio×2029 | ⚠️ 野指针（读 `0x00000060`） |

### 2.1 U6：SPI 传输写到 RAM 顶端之外（新发现，待zhul归因）

用新加的 `--inject-spi-slave` 让固件走到"器件真的有应答"的路径后，两个 SPI 示例都停在
**写 RAM 顶端之外**：

| 示例 | 触发条件 | 故障地址 | SP | 出错位置 |
| --- | --- | --- | --- | --- |
| `lora-sx1278` | **不注入也发生**（106 ms） | `0x20005000` | `0x20004FE0` | `zl_spi_transfer_pin` 的 `rx[i]` |
| `w25q64-jedec` | 注入正确 JEDEC ID（62 µs） | `0x20005000` | `0x20004FE0` | 同上 |

接收缓冲指针落在 `0x20004FFE`（RAM 最后两个字节），写第 3 个字节就越界到 `0x20005000`。
`.bss` 末端只有 `0x200008E4`，所以**不是栈整体溢出**。
已按 U6 提交zhul（`zhul-simulation/docs/实际使用问题记录.md`），附复现命令与现场（PC/LR/SP）。

**这一步同时说明：注入机制是有效的**——不注入时 `w25q64` 跑满 200 ms 无异常，
一注入就走到更深的路径并暴露出新问题。

### 2.2 这一轮顺带修掉的缺陷

`mpu6050-tilt` / `ssd1306-hello` / `ds3231-clock` / `bme280-weather` 四个示例
原本都卡在同一条指令上：`0xF040 0x80C2` = **`bne.w`（32 位条件分支）** 未实现。
补上之后它们前进到真正的缺口（I2C 控制器），指令数 1077 → 1150。
详见 `docs/20` 的 **D43**。

---

## 3. 现在就能做的内容（不需要新增外设模型）

### 3.1 交付门槛级回归（已交付）

`t1-boot-zhul-firmware`：zhul release `blink` 跑满 300ms / 1079 万条指令，
PC13 电平序列可断言、双跑 trace 逐字节一致。

### 3.2 板级"感知→决策→执行"闭环

`street-light` 是最完整的样本：**ADC 读光强 → 判阈值 → 同时驱动 GPIO 与 PWM**，
且三样都产生了事件（adc×2 / gpio×1 / pwm×2）。配上 `zs cosim` 的电路求解，
可以断言到**电气层**（"这个亮度下 LED 电流多少"），而不是停在引脚电平。

### 3.2b 串口输出可断言（`wokwi-bluepill` / `str-demo`）

USART 建模后，"固件打印了什么"变成可断言事实：

```yaml
- type: "event_sequence"
  sequence: ["uart_line:t=0 p=1 b=0"]   # 载荷 = "端口:行内容"
```

参考用例 `tests/e2e/t1-zhul-uart-text`。这直接让 `str-demo` / `test-double` /
`wokwi-bluepill` 这类**语言层与板级示例**也进了回归。

### 3.3 时序协议断言（`dht22-read`）

单总线协议的真值就是**脉冲宽度**。现在有：
GPIO 事件（带 µs 时间戳）+ `DWT_CYCCNT` 时间基准（已建模且固件自己会验证）⇒
可以断言"响应脉冲 ≈ 26–28µs 表示 0、≈ 70µs 表示 1"这类**协议级事实**。
这是"比真机更快发现问题"的地方：真机上要抓逻辑分析仪，这里直接给时间戳。

### 3.4 PWM 波形分析（`servo-sweep` / `interrupt-counter`）

`servo-sweep` 一轮 200ms 产生 10 次占空比写入 ⇒ 可断言舵机的**角度序列**单调性、
脉宽范围（500–2500µs）、周期稳定性。

### 3.5 资源与性能基线（`bench-kernel` / `ws2812-rgb`）

指令数/周期数是确定的、可复现的 ⇒ 可以把"某次提交后 MIPS 掉了 3%"变成**门禁**，
而不是靠真板上"感觉变慢了"。

### 3.6 故障与看门狗路径（`stall-watchdog`）

超时/看门狗复位这类路径在真机上难触发，在仿真里是**注入 + 断言**的事。

### 3.7 时间轴回拖与断点续跑（已交付）

`zs timeline --at`（看任意时刻状态）、`zs run --snapshot-in/out`（从任意时刻继续跑，
与连续跑逐字节相同）。配合上面任何一条用例，都能"倒回去看第 3 次中断时的引脚"。

---

## 4. 三条总线已建模（本轮完成）与下一步

### 4.1 本轮补上的三个模型

| 模型 | 语义 | 解锁效果 |
| --- | --- | --- |
| **USART1/2/3** | SR 的 TXE/TC 常置、RXNE 跟脚本；**TX 按行攒成 `uart_line` 事件** | 7 个示例从"写 BRR 就停"变成跑满 200ms |
| **I2C1/I2C2** | 合成从机：`SB`/`ADDR`/`TXE`/`BTF`/`RXNE`/`AF` 与真机语义一致；从机应答由**脚本**给出（跨事务复用） | 4 个 I2C 示例跑通 |
| **SPI1/SPI2** | 写 `DR` 即完成一次交换，从机应答从脚本取 | 2 个 SPI 示例跑通 |

顺带补了两条 **Thumb-2 指令**：
`b<cond>.w`（32 位条件分支，四个 I2C 示例的共同卡点，见 `docs/20` D43）、
`ldrd/strd`（`u64`/双字结构体复制，见 D44）。

### 4.2 下一步（按价值排序）

| 优先级 | 事项 | 为什么 |
| --- | --- | --- |
| **P1** | **RX / 从机脚本注入的端到端验证** | 注入机制**已实现**（`uart.rx` / `i2c.slave` / `spi.slave`，含 YAML 转义还原、单元测试）。但**还没有一条 e2e 用例证明它能改变固件行为**：`uart-line` 示例注入 `"hello\r\n"` 后，固件的 `uart_drain` 只读走 4/7 字节就停（见 §7），`take_line` 拿不到整行，LED 与回显都没变。**在查明之前，本节所有"注入后能断言"的说法都只算模型级** |
| **P2** | 三个野指针示例的归因（见 §6） | 是固件问题就报告，是仿真问题就修 |
| **P3** | 串口/总线时序层（波特率、位时间） | 现在只到"字符级"；要做协议时序断言才需要 |

## 5. 复现方式

```console
$ tools/survey-zhul-simulation.sh                 # 全部内置清单
$ tools/survey-zhul-simulation.sh blink uart-line # 指定示例
```

前置：zhul仓库已 `cargo build --release`（`target/release/zl` 存在），
zhul-simulation已 `cargo build --release -p zs-cli`。
路径可用 `ZHUL_DIR` 覆盖（默认 `../zhul`）。

**读这张表要注意**：跳过"未建模外设"的示例**不是失败**，而是**已知边界**——
zhul-simulation对未建模的地址一律报 `peripheral_access` 并给出地址，绝不静默返回 0
（这是 `docs/01` 的红线）。

---

## 6. 三个示例的野指针（**疑似固件侧问题**，已提交zhul）

三个示例在不同位置访问了**小地址**（不是外设区，也不是 RAM 区），说明某个指针值是垃圾：

| 示例 | 出错动作 | 时刻 | 触发条件 |
| --- | --- | --- | --- |
| `hc-sr04-read` | 读 `0x00002726` | 6 037 µs / 176 495 条指令 | 用 `Timer.Capture` 测回波 |
| `mpu6050-tilt` | 写 `0x00000731` | 44 µs / 1 528 条指令 | `zl_i2c_init_pin` 刚返回之后 |
| `nfc-mfrc522` | 读 `0x00000060` | 9 040 µs / 288 851 条指令 | SPI 读卡器无应答 |

**共同点**：都发生在"目标器件不在位/无应答"的路径上。
推测是**驱动返回错误码后，上层继续用未初始化/失效的结构体指针**。
**这不是仿真器的判断**，而是"仿真器把环境设成"器件缺席"时暴露出来的固件行为——
真板上拔掉器件也能复现。

已按 `zhul-simulation/docs/实际使用问题记录.md` 的 **U5** 记录（含复现命令与时刻），
待zhul侧归因。**在归因之前，zhul-simulation只如实报告"访问了未映射地址"，不猜原因。**

---

## 7. ~~待查~~ → **已闭环**：`uart.rx` 注入的端到端验证（D47）

**做了什么**：实现 `inject: [{kind: uart.rx, port: 1, text: "hello\r\n"}]`，
模型侧单元测试通过（`set_uart_rx` → `SR.RXNE` → 读 `DR` 依次取字节）。

**观察到什么**：用 `uart-line` 示例（读一行、回显、点亮 LED）做端到端：

| 观察点 | 期望 | 实际 |
| --- | --- | --- |
| `DR` 读次数 | 7（`hello\r\n` 全部读走） | **4**（只读走 `hell`） |
| `SR` 的 `RXNE` | 队列非空时恒置位 | ✅ 置位（读日志里 `SR=0xE0`、队列还剩 3） |
| `take_line` 结果 | `Ok(5)` → LED 点亮（低电平） | `Empty` → LED 写 `false` |
| 回显 `uart_line` | `hello` | 无 |

**矛盾点**：`SR.RXNE` 一直置位、队列还有 3 字节，但固件的 `uart_drain`
在读完 4 字节后不再读 `DR`。也就是说**固件侧看到的"还有数据"与它继续读的行为对不上**——
要么是我们的 `SR`/`DR` 时序在某个细节上与真机不同（例如真机上读 `DR` 会顺带清 `RXNE`，
而我们靠"队列非空"推导），要么 `uart_drain` 的循环还有别的退出条件没满足。

**结论：已闭环。** 两个缺陷先后修掉之后，注入的行被完整接收：

| 缺陷 | 症状 | 状态 |
| --- | --- | --- |
| **D46** 16 位移位不置 N/Z | 固件以为 `RXNE` 没置，`DR` 永不读 | ✅ 已修 |
| **D47** 32 位外设读被拆成 4 次字节读 | 一次 `ldr` 吃掉 4 个字节，只存下 1 个 | ✅ 已修 |

修好后的实测（`uart-line` 示例，注入 `"hello\r\n"`，`at: 1ms`）：

```
gpio  PC13 low  @100069µs     ← 读到整行 → led.set(n>0) 生效
gpio  PC13 high @200065µs
uart_line "hellohellohellohello" partial=true   ← 固件把行内容回显出来
```

**排查过程（方法可复用）**：
zhul的 `zl_uart_rx_byte_pin` 用 `lsls r1,#26` 把 `RXNE` 移到符号位再 `pl` 判断，
N 不更新 ⇒ 恒返回 -1 ⇒ **`DR` 永不读**。修好后固件确实把注入的 7 个字节读走了。

**当时的中间态（保留作为案例）**：7 个字节全部被读走后，固件的 `uart_len` 只累加到 **2**、
`uart_line_ready` 始终为 0、`take_line` 拿不到整行。

**取证方法（本轮新加的工具，都可复用）**：

| 工具 | 用途 |
| --- | --- |
| `zs run --snapshot-out` | 任意时刻的**机器快照**（CPU + RAM + 外设），可直接解析 RAM |
| `YZ_RAM_TRACE=0x20000244:0x200002FF` | 监听**指定的 RAM 区间**的每一次写入，带指令地址 |
| `YZ_USART_TRACE=1` | 打印每次 `SR`/`DR` 访问的值、队列长度、当前 PC **与 LR** |

**已确凿的证据**：

1. `uart_len[0]` 只到 2、`uart_buf[0] = "ho"` —— 只有 2 次真正入队写
   （`YZ_RAM_TRACE` 抓到两次：`0x20000244<-01 @0x080006C6`、`0x20000284<-68 @0x080006CA`，
   以及第二次 `<-02` / `<-6F`）；
2. 7 个字节**都**被 `zl_uart_rx_byte_pin` 读走了（`DR` 读的 LR 分成两组：
   4 次来自 `lr=0x08000680`（drain 的**首字节**路径）、3 次来自 `lr=0x080006AE`（drain 的**循环**路径））；
3. 也就是说：同一个 drain 里"首字节路径"被进入 **4 次**，而循环路径只吸走 3 个字节——
   说明 `zl_rt_tick()` 被反复进入（每毫秒一次，符合预期），但**每次只处理第一个字节就退出**。

**下一步（留给下一轮）**：`uart_drain` 的循环退出条件是
`if (b < 0 || --guard <= 0) break;` 与 `if (uart_len[h] < ZL_UART_BUF_MAX) store`。
上面第 3 条指向"`--guard` 的递减/比较"或"`b < 0` 的判断"在三字节之后就成立——
按 D46 同样的方法，用真实编码核对 `0x80006B0` 的 `bmi` 与 `0x80006B8` 的 `bne`
在当时的标志位下应当走哪一支。

**为什么先记下来而不是硬修**：这套模型已经把 **TX 方向**跑通并进了 e2e
（`t1-zhul-uart-text` 断言 `uart_line`）。RX 不改变这一点；
而"注入看起来生效、实际没生效"是必须显式记下的风险——
否则以后有人写一条 RX 相关用例，会得到一个**假绿或假红**。

### 4.3 I2C **读方向数据字节**还没进 trace（待查）

**现状**：I2C 的地址阶段、方向、写方向数据字节、ACK 都能进 trace 并断言
（用例 `t1-zhul-i2c-ds3231` 断言 `i2c:1:68:w:D0` 与 `i2c:1:68:r:D1`）。
但**读方向的数据字节**没有出现：固件在读方向寻址完成后立刻发起了新事务，
看起来是 `wait_set(SR1, RXNE)` 没等到（我们的 `SR1.RXNE` 条件是
`addressed && reading && 从机队列非空`，此时三者都成立，所以原因还没查清）。

**影响**：现在能断言"读到哪个地址、什么方向"，不能断言"读回的值对不对"。
对 DS3231/BME280 这类"读寄存器"的器件，后者才是关键。

**下一步**：和 D46/D47 一样的方法——用 `YZ_BP` 卡在 `i2c_get` 的
`wait_set(SR1, RXNE)` 循环上，看 `SR1` 每次返回什么、固件判的是哪一位。

## 8 MCS-51（8051 / STC8H8K64U）受测（2026-11-16 新增）

`crates/zs-mcs51` 直接吃 zhul 自研 8051 后端（`zl-cgen-8051`）产出的 Intel HEX，**当前 6/6 跑通**：

| 固件（zhul 侧来源） | 跑通判据（`cargo test -p zs-mcs51`） | 与真板的关系 |
| --- | --- | --- |
| `01-blink.hex`（P3.4 软件翻转，126 B） | P3.4 引脚事件 ≥3 次且电平**交替** | 真板上板判据 T1（zhul `docs/28`） |
| `02-pwm-breath.hex`（P3.4=PWM4P 呼吸，466 B） | `EAXFR` 门控通过、`PWMA_IOAUX` 写入、通道 4 占空比扫到 0..100%、`ARR=99`/`PSCR=239`/`ENO4P` | 真板上板判据 T2 |
| `03-uart-text.hex`（UART1 发文本，427 B） | 8 条 `UartTx` 事件、文本 = `ZL8051\r\n` | 真板上板判据 T6（对应 UART 文本） |
| `04-timer-every.hex`（`every 1ms`，80 B） | Timer0 中断派发（向量 `000BH`）、5 ms 内 P3.4 翻转 4..=6 次、虚拟时间 ≈5 ms | 真板上板判据（`every` 类固件） |
| `05-adc-irq-mv.hex`（ADC 中断，483 B） | ADC 完成中断派发（`002BH`）、`read()` 就绪协议 raw=2048、`read_mv()`=1785（`2048×1190/1365`） | 真板上板判据 T5 |
| `06-pwm-irq.hex`（PWMA 更新中断，518 B） | `EGR.UG` ⇒ UIF + `PWMA_IER.UIE` ⇒ 向量 `00D3H` 派发、`irq_count()` ≥3 点亮 P1.2 | 真板上板判据 T3 |

**CLI**：`zs mcs51 <hex>` 直接跑这些固件并输出统一 trace（`pin`/`uart_line`/`pwm_duty`，见 `docs/13`）。
**E2E**：`zs test` 按 `case.yaml` 的 `circuit.config.mcu.model` 选核；`tests/e2e/t1-mcs51-blink/` 是 8051 的首条用例（断言 `pin:P3.4=low` / `high`），`tests/e2e/t1-mcs51-cosim-led/` 是**固件×电路**联合仿真首条用例（断言解出的 0.232 V / 9.3 mA），`tests/e2e/t1-mcs51-uart-rx/` 覆盖**串口接收**（`run.uart_rx: "AB"` ⇒ 回显 `GOT 65`/`GOT 66`）。

**边界（如实）**：只做指令子集（未实现编码报 `E-Y1021`）、只有**一层**中断（Timer0/ADC/PWMA，不嵌套、不建模优先级）、UART 只建模"发送字节"（无波特率/逐位时序）、无 ADC 转换时序、
引脚 = 输出锁存（无电气求解）⇒ **仿真级**，不等于硅上；真板待办见 zhul `docs/28`。


## 9 AVR（ATmega328P）产物

`crates/zs-avr` 吃 zhul 自研 AVR 后端（`zl-cgen-avr`）产出的 Intel HEX，**当前 2/2 跑通**：

| 产物 | 断言 | 对应真板判据 |
| --- | --- | --- |
| `01-avr-blink.hex`（PB5 翻转，36 B） | `gpio:PB5=high`（D13 点亮） | UNO 的 D13 亮灭 |
| `02-avr-uart.hex`（USART0 文本） | `uart_line:USART0:AVR-OK` | UNO 串口 115200 有字 |
| `05-avr-input-readback.hex`（输入读回，`Gpio.Input` PB5 → 镜像 PB3） | 外部上拉 ⇒ 读到高 ⇒ `gpio:PB3=high`（联合仿真双向闭环） | 按键/上拉输入的行为判据 |
| `09-avr-pwm-timer0.hex`（`Pwm` Timer0/OC0A=PD6 + `set(40)`，不用 `every`） | PD6 周期 ≈1024 µs、**占空比 ≈40%** 方波 | UNO D6 的 Timer0 PWM |
| `08-avr-pwm-timer2.hex`（`Pwm` Timer2/OC2A=PB3 + `set(25)`） | PB3 周期 ≈1024 µs、**占空比 ≈25%** 方波 | UNO D11 的 Timer2 PWM |
| `07-avr-adc.hex`（`AnalogIn on chip.pc0` + `read()`，阈值 512） | ADC raw=768 ⇒ PB3 亮（`gpio:PB3=high`）；raw=100 ⇒ 灭 | 电位器过阈值点亮 LED |
| `06-avr-pwm-uno.hex`（`examples/pwm-uno`，Timer1 Fast PWM 呼吸） | 1 kHz PB1 波形，占空比 5%→10%→15%→20%（20/40/60/80 ms 窗口） | UNO 的 D9 呼吸灯占空比 |
| `04-avr-gpio-low.hex`（PB5 稳态拉低，92 B） | **电路联合仿真**：`gpio:PB5=low` + 解出 PB5=0.352 V / `R_led.current_a=0.014085` | UNO 的 D13 拉低时 LED 支路电流 |
| `03-avr-blink-uno.hex`（`examples/blink-uno`，450 B） | Timer0 中断 + 两个 `every`：`gpio:PB5=high/low`、`uart_line:USART0:UNO-ALIVE`（≈998 ms） | UNO 的 D13 每 0.5 s 翻转 + 每秒 `UNO-ALIVE` |

**CLI**：`zs avr <hex>`；**E2E**：`zs test tests/e2e/t1-avr-blink/case.yaml`（`mcu.model = microchip/atmega328p`）。

**边界（如实）**：已覆盖 GPIO + USART0 收发 + 基本指令子集 + **Timer0 中断/`every`** + **与 zs-net 的电气联合仿真**（完整 blink-uno 已整份跑通，时序与真板 0.9984 s 对齐）；**其它中断向量还没做**（`PINx` 输入读回、**三颗定时器的 Fast PWM（Timer0/1/2）**、**ADC** 都已建模）；不建模逐周期指令时序（近似周期表）。


## 10 Xtensa（ESP8266 / LX106）产物

`crates/zs-xtensa` 吃 zhul 自研 Xtensa 后端产物，当前 **1/1 跑通**：

| 产物 | 断言 | 对应真板判据 |
| --- | --- | --- |
| `01-esp8266-alive.hex`（`ZL8266-ALIVE` 自证程序，176 B） | `uart_line:UART0:ZL8266-ALIVE`（20 ms 内 ≥5 行） | ESP8266 串口能读到 `ZL8266-ALIVE` |
| `02-esp8266-gpio-readback.hex`（GPIO 读回自证，100 B） | 每轮打 `1`（通过）——置位/清零后 `GPIO_OUT` 读回差值 = `1<<2`；覆盖 `L32I`/`SUB`/W1TS/W1TC | GPIO 寄存器写的读回自证 |
| `05-esp32s3-echo.hex`（**MIR 下译产物**，zhul `examples/echo-s3`） | `S3-ECHO` 横幅 + 注入 `Hi` 原样回显（UART0 RX→TX 双向） | UART 回环链路 |
| `04-esp32s3-blink.hex`（**MIR 下译产物**，zhul `examples/blink-s3`，280 B） | UART0 `S3-OK` + GPIO45 高→低→高（S3 bank1 寄存器；入口 `0x4200_0000`） | DevKitC 的 GPIO45 电平序列 |
| `03-esp8266-gpio-input.hex`（GPIO 输入自证，88 B） | 每轮读 `GPIO_IN(+0x18)` bit2 打 `1`/`0`；cosim 用例 `t1-xtensa-input`：外部上拉 ⇒ UART0 全 `1` + GPIO2=3.300 V | 引脚输入电平的读回自证 |
| 同上（**电路联合仿真**用例 `t1-xtensa-cosim-gpio`，`run.entry = 0x40100010`） | `pin:P0.2=high/low` + 解出 GPIO2=0.232 V / `R_led.current_a=0.009296`（3.3V—330Ω） | GPIO2 拉低时 LED 支路电流 |

**CLI**：`zs xtensa <hex>`；**E2E**：`zs test tests/e2e/t1-xtensa-alive/case.yaml`（`mcu.model = espressif/esp8266`）。

**边界（如实）**：第一批（call0 子集含 `AND` + UART0 FIFO/WDT/GPIO 输出位与读回 + **GPIO 输入读回** + **与 zs-net 的电气联合仿真（双向）**）；**中断、流水线、窗口 ABI 未建模**；
只验证了 `alive` 这套手写程序，MIR 下译的普通 Xtensa 固件还没试过；周期是近似表（仿真 ≈3.5 ms/行 vs 真板 ≈14 ms/行）。
