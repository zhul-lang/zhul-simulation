# MCU 与外设模型

> zhul-simulation（Youzhu）设计文档 · 模块 04 · 版本 v0.1 · 2026-10-13 · 状态：草案（可评审）
>
> 索引：[README.md](README.md) ｜ 相关模块：[00 术语与错误码](00-术语与错误码表.md) ｜ [02 架构](02-总体架构与子系统.md) ｜ [03 执行内核](03-执行内核与镜像加载.md) ｜ [05 求解器](05-电气网络与求解器.md) ｜ [06 虚拟时间](06-虚拟时间与事件总线.md) ｜ [09 引脚系统](09-引脚系统.md) ｜ 契约：[zs-project.schema.json](../spec/schema/zs-project.schema.json) ｜ [component.schema.json](../spec/schema/component.schema.json)

---

## 1. 职责与边界

**职责**：把「型号 + 固件写进来的一串地址与值」变成「寄存器状态 → 引脚驱动状态 → 中断」。

| 做 | 不做 |
| --- | --- |
| 声明型号的存储器布局、外设实例、中断线、引脚复用矩阵 | 取指、译码、异常进入退出（[03](03-执行内核与镜像加载.md)） |
| 声明每个寄存器的访问语义（可读/可写/只写/读清） | 决定引脚上的电压（[05](05-电气网络与求解器.md)） |
| 实现寄存器行为：位域、计数、状态机、事件排期 | 知道「LED」是什么（[02§1.1](02-总体架构与子系统.md)） |
| 把外设事件排进虚拟时间并置位 NVIC | 决定仿真何时结束（运行时的事，[06](06-虚拟时间与事件总线.md)） |
| 把「逻辑电平」翻译成引脚的受控阻抗与输入阈值 | 计算亮度、像素、声音 |

**与内核的分工是硬边界**：内核 `zs-core` 只认「地址区间 + 访问属性」，`zs-model` 才认寄存器位。反例：把 `0x4001_080C` 写进 `zs-core`，内核就开始懂 GPIO 了——下次换一款芯片要改内核，MMIO 归属判定与寄存器语义就缠在一起，[03§7](03-执行内核与镜像加载.md) 那条分发链也就名存实亡。

## 2. 型号描述（Model Description）的数据契约

### 2.1 形态：mcu 是元器件包里的一种 `category`

[02§7](02-总体架构与子系统.md) 把「MCU 型号」列为四个扩展点之一。落地形态：**MCU 型号 = 一个元器件包**（`component.yaml` 的 `category: "mcu"`，取值域见 [component.schema.json](../spec/schema/component.schema.json) `$defs.component.category`），`model` 为 `kind: code`（`zs-model` 提供寄存器行为）或 `declarative`（纯数据，由通用外设模型解释）。

> **参考型号包**：[`models/mcu/st.stm32f103c8t6/`](../models/mcu/st.stm32f103c8t6/component.yaml)——与元器件包同格式，但落在 `models/mcu/` 而不是 `components/`，目录结构本身就在说明「型号不是电路元件」。
>
> **数据契约**：[mcu-model.schema.json](../spec/schema/mcu-model.schema.json) 已落地（型号专属字段）。本节字段以该 schema 为准；两者不一致时先改 schema 再改本文档。

| 块 | 回答的问题 | 谁从 SVD 来 | 谁必须手写 |
| --- | --- | --- | --- |
| `memory[]` | Flash/RAM/OTP/外设区间在哪、多大、可否写 | ✅ `memory` 段 | RAM 别名、可自编程 Flash 的页大小 |
| `clock` | 时钟源、分频、可达上限、外设门控位 | ⚠ 部分（门控位有） | 树形结构、倍频范围、失效后果 |
| `peripheral_blocks[]` | 每个实例的基址与寄存器区（含偏移、位宽、位域） | ✅ `peripheral` + `register` + `fields` | 访问语义、读回语义、行为描述 |
| `pins[]` / `alternate_functions[]` | 封装管脚 ↔ 端口引脚 ↔ 复用信号 | ❌ **SVD 不含封装引脚** | 全部（数据手册） |
| `interrupts[]` | 中断线名 ↔ 向量号 ↔ 触发源 | ✅ `interrupt` | 触发源与优先级分组策略 |
| `cpu` | 架构、指令子集、NVIC 优先级位数、是否有 FPU | ✅ `cpu` / `nvicPrioBits` | 指令子集裁剪与近似口径 |

**为什么这样切**：SVD 描述的是**寄存器映射**，不是封装引脚，也不是驱动行为。这条分工与zhul一致（[07-包与构建系统](../../zhul/docs/07-包与构建系统.md)§4：生成 `registers.h`/`interrupts.h`，手写引脚能力表与驱动），但zhul-simulation**独立实现解析**：`zl-svd` 产出 C 头文件与 `chip.toml`（服务编译期），zhul-simulation要的是运行期可查询的寄存器模型与电学参数（服务仿真）。两者共用「SVD 是唯一寄存器真相、引脚表手写、生成结果与 SVD 做 `--check` 回归」三条纪律，不共用代码。

### 2.2 一个可评审的骨架（STM32F103C8T6 片段）

```yaml
schema_version: "1.0"
mcu:
  id: "st/stm32f103c8t6"
  cpu: { arch: "armv7-m", profile: "cortex-m3", nvic_prio_bits: 4, fpu: false }
  memory:
    - { kind: "flash", origin: "0x08000000", length: "64K", writable: "self_program" }
    - { kind: "ram",   origin: "0x20000000", length: "20K" }
  clock:
    sources: [{ id: "hsi", hz: 8000000 }, { id: "hse", hz: 8000000 }, { id: "lsi", hz: 40000 }]
    default_chain: { src: "hse", sysclk: 72000000, ahb_div: 1, apb1_div: 2, apb2_div: 1 }
    max_hz: { sysclk: 72000000, pclk1: 36000000, pclk2: 72000000 }
  peripheral_blocks:            # 只列两个，其余同构
    - id: "GPIOA"
      base: "0x40010800"
      registers:
        - { name: "CRL",  offset: "0x00", width: 32, access: "rw", readback: "cached_last_write" }
        - { name: "IDR",  offset: "0x08", width: 32, access: "ro", readback: "live_status" }
        - { name: "ODR",  offset: "0x0C", width: 32, access: "rw", readback: "cached_last_write" }
        - { name: "BSRR", offset: "0x10", width: 32, access: "wo", readback: "zero" }
        - { name: "BRR",  offset: "0x14", width: 32, access: "wo", readback: "zero" }
    - id: "USART1"
      derived_from: "USART"
      base: "0x40013800"
      clock_gate: { bus: "apb2", bit: "RCC_APB2ENR.USART1EN" }
      clock_source: { bus: "pclk2" }
  pins: [ { id: "PA9", number: "30", af: ["USART1_TX", "TIM1_CH2"] } ]
  alternate_functions:
    - { signal: "USART1_TX", pin: "PA9", exclusive: true, requires: { clock_gate: "apb2.usart1" } }
    - { signal: "JTDI",      pin: "PA15", exclusive: true, requires: { debug_release: ["JTAG"] } }
  interrupts:
    - { name: "USART1", number: 37, priority_bits: 4, source: "peripheral:USART1" }
```

三条硬性要求（每条都有反例）：

1. **`access` 与 `readback` 必填**。缺了就会落到「读回上次写入」的默认假设上——而 F103 的 `BSRR` 读回 0、`SR` 读回真实状态、`ODR` 读回缓存，三种都在同一颗芯片上（见 §4）。
2. **`exclusive` 必须显式**。`PA15` 默认被 `JTDI` 占着，不写 `debug_release` 就会让「PB3/PB4 当 SPI1 用」静默失效，现场表现是「代码没错但 SPI 没波形」。见 [09](09-引脚系统.md) 的复用冲突判定。
3. **`requires` 里的时钟门控必须参与可达性检查**，否则「时钟没使能，寄存器写入被吞」在仿真里不会被发现（§8）。

### 2.3 `zs.toml` / 网表 / 型号描述三者的分工

| 事实 | 来源 | 冲突时的行为 |
| --- | --- | --- |
| 型号 id、时钟覆盖、存储器覆盖、外设实例 ↔ 网络/对端 | `zs.toml`（[zs-project.schema.json](../spec/schema/zs-project.schema.json) `mcu`） | 型号不存在 → `E-Y2001`；`memory_overrides` 与型号声明矛盾 → `E-Y2005`（见 [00§6](00-术语与错误码表.md)） |
| 谁和谁连在一起、实例引用哪个 `component` | 网表 `*.net.yaml` | 引脚名不存在 → `E-Y3002` |
| 型号的事实：布局、基址、位域、复用矩阵、电学默认值 | 型号描述（`.zspkg`） | 应用不得改型号包（同zhul「应用不得修改芯片包」） |
| 具体实例怎么接、引脚指向哪个网络 | `mcu.peripherals` + 网表 | 声明了型号没有的实例 → `E-Y2002` |

**反例**：把 `usart3` 写进 `mcu.peripherals` 但用的是 C8T6（只有 USART1/2/3 中的前两个引脚可用，第三路无可用引脚）→ 必须在**加载期**报 `E-Y2002` 并列出该型号可用实例，而不是等固件跑到 `USART3->CR1` 才报通用故障。

## 3. MCU 模型的两层：核 + 外设

| 层 | 内容 | 归属 | 快照归属 |
| --- | --- | --- | --- |
| 核 | 寄存器组、SP/PC/xPSR、MSP/PSP、内存、NVIC、SysTick、SCB、MPU | `zs-core` | `zs-core` 段 |
| 外设 | 配置/状态寄存器、计数器、移位寄存器、FIFO、事件排期、引脚驱动状态 | `zs-model` | `zs-model` 段（按实例） |
| 接缝 | MMIO 区间表 + `read/write/tick` 三个动词的 ABI（`tick` 必须有：定时器计数、UART 移位、ADC 转换是**随时间自己走**的，只靠 MMIO 回调无法建模） | `zs-spec` 类型 | 两个都存，恢复时按实例 id 绑定 |

## 4. 寄存器读回语义

[03§7](03-执行内核与镜像加载.md) 定了纪律：**读 MMIO 必须返回模型算出来的值**。型号描述把每个寄存器归入三类之一：

| 类别 | `readback` | 含义 | F103 实例 | 读不到正确值的后果 |
| --- | --- | --- | --- | --- |
| 读回缓存 | `cached_last_write` | 返回上次写入值（受位域可写性约束） | `GPIOx_ODR`、`TIMx_ARR`、`USART_BRR` | 固件回读校验失败，误判初始化没生效 |
| 读回 0 / 常量 | `zero` / `constant` | 只写寄存器读回 0；保留位读回 0 | `GPIOx_BSRR`、`GPIOx_BRR`、只写命令寄存器 | 固件把「读回 0」当成错误 → 误报 |
| 读回真实状态 | `live_status` | 由**当前硬件状态**算出，含读清副作用（`clear_on_read` 子类） | `GPIOx_IDR`、`USART_SR`、`TIMx_CNT`、`ADC_DR`、`EXTI_PR` | 用 GPIO 电平驱动 LED 的假绿灯，正是 [01§3](01-定位与原则.md) 要禁止的那条路 |

读清类寄存器必须逐位声明（`USART_SR.RXNE/ORE`、`TIMx_SR.UIF`、`EXTI_PR` 都是「读后归零」，固件漏读一次就丢一个事件）。三条纪律：

1. **读副作用必须写进 trace**（`mmio_read` 带 `cleared_flags`），否则「中断只进一次」这类问题的定位成本会翻倍。
2. **缺省不是「读回缓存」**：型号描述没写 `readback` 就拒绝加载（`E-Y2005`），不允许猜。
3. **`GPIOx_IDR` 必须来自电气求解**：`IDR` 的第 n 位 = 该引脚节点电压按 [05§5.2](05-电气网络与求解器.md) 阈值判定的结果，低于 0.3·VDD 为 0、高于 0.7·VDD 为 1、中间为 `Unknown`（`Unknown` 时产生 `pin_unknown` 事件，**不得**塌成 0）。

## 5. 位域与 read-modify-write 竞争

### 5.1 写清位（BSRR / BRR 类）

| 写法 | 生成的 MMIO 序列 | 语义 | 评价 |
| --- | --- | --- | --- |
| `GPIOA->ODR |= (1<<5)` | 读 `ODR` → 或 → 写 `ODR` | 读-改-写 | 在同一引脚上会被别处的写竞争覆盖 |
| `GPIOA->BSRR = (1<<5)` | 单次写 | `BSRR[5]=1` 置位 PA5、`BSRR[21]=1` 复位 PA5；读回 0 | **推荐**，与zhul `led.set(true)`「单次 BSRR 写，无 read-modify-write」的语义一致 |
| `GPIOA->BRR = (1<<5)` | 单次写 | 只复位 | 同上 |

**为什么必须支持 BSRR**：zhul [05-外设与协议](../../zhul/docs/05-外设与协议.md)§3.1 已经把「单次 BSRR 写」写进了能力契约。zhul-simulation若只实现 `ODR` 的位域访问，就会与这条契约脱节，且无法复现下面这个真实故障。

### 5.2 竞争是怎么被观察到的

```c
void EXTI0_IRQHandler(void) { GPIOA->ODR |= (1 << 6); }   // 读-改-写
int main(void) { for (;;) {
    GPIOA->ODR |= (1 << 5);   // 若在这条写与它的写回之间插入 ISR，
    GPIOA->ODR &= ~(1 << 5);  // 主循环对 PA5 的写回会覆盖 ISR 的写 → 丢一次翻转
} }
```

zhul-simulation的模型**不重排、不合并** MMIO 访问：ISR 只在时间戳允许的位置进入（[03§6](03-执行内核与镜像加载.md)）。因此丢写可复现，trace 里能看到两次写 `ODR` 的完整值。**反例（禁止）**：为让「LED 看起来正常闪」而在模型里把 `ODR` 的写按位合并——那是在替固件修 bug。

### 5.3 位域访问的记账规则

| 位域属性 | 读 | 写 | 反例 |
| --- | --- | --- | --- |
| 读写位 | 返回当前值 | 按掩码写入 | — |
| 只读位（状态） | 返回真实状态 | **忽略**（不报错，不置位） | 固件写 `USART_SR.TXE=1` 期望「发一个字节」——硬件忽略，zhul-simulation也必须忽略并记账 |
| 只写位（触发） | 返回 0（或常量） | 触发行为 | 把 `BSRR` 当普通寄存器读回上次值 |
| 保留位 | 返回 0 | 忽略 | 读到随机值，固件误判复位来源 |
| 读清位 | 返回状态并清位 | 忽略 | 重复读导致漏事件 |

## 6. 外设 `kind` → MCU 的映射

外设 `kind` 是[zhul冻结的闭集](../../zhul/docs/05-外设与协议.md)§2。zhul-simulation的 MCU 模型对每个 kind 必须同时给出**寄存器行为**与**引脚电学行为**，并声明它占用的**物理资源**。

| kind（zhul闭集） | 寄存器行为（`zs-model`） | 引脚电学行为（交给 [05](05-电气网络与求解器.md) 的桥接） | 占用资源 | 排期来源 |
| --- | --- | --- | --- | --- |
| `Gpio.Output` | `CRL/CRH` 模式位 → 驱动状态；`BSRR/BRR/ODR` 写、`IDR/ODR` 读 | 推挽到 VDD/VSS 各 25 Ω 受控电阻 | 1 引脚 | MMIO 写 |
| `Gpio.Input` / `Gpio.InputPullUp` | `CRL/CRH` 输入模式 + 上/下拉位；`IDR` 读回求解结果 | 40 kΩ 到对应轨 + 输入阈值 | 1 引脚 | 求解触发 + 边沿 |
| `Gpio.Exti` | `EXTI_IMR/RTSR/FTSR/PR`；边沿检测在**求解后的电平序列**上做 | 高阻输入 + 阈值 | 1 引脚 + 1 EXTI 线 | 电平变化 |
| `Gpio.OpenDrain` | `CRL/CRH` 开漏位 | 只到 VSS 的 25 Ω；高=1 GΩ | 1 引脚 | MMIO 写 |
| `Pwm` | `PSC/ARR/CCR/CCMR/CCER`；比较匹配产生引脚翻转 | 该引脚在「强驱动」与「高阻」间周期切换（25 Ω / 1 GΩ） | 1 定时器通道（+互补 2 引脚） | 定时器事件 |
| `Timer.Capture` | `CCMR/CCER/SR/CCR`；捕获瞬间锁存 `CNT` | 高阻输入 + 阈值 + 边沿 | 1 定时器通道 | 电平变化 |
| `Uart` / `Rs485` | `SR/DR/BRR/CR1..3`；发送完置 `TC`、收字节置 `RXNE`；`Rs485` 另有 DE 引脚 | TX 推挽、RX 高阻输入 + 阈值；DE 推挽 | 1 USART + 2 引脚（+1 DE） | 位时间事件（虚拟时间） |
| `Spi.Master` / `Spi.Slave` | `CR1/CR2/SR/DR`；交换按位推进，`BSY` 期间 `DR` 写阻塞 | SCK/MOSI/CS 推挽、MISO 高阻或推挽（由 `SSM` 决定） | 1 SPI + 3–4 引脚 | 位时间事件 |
| `I2c.Master` / `I2c.Slave` | `CR1/CR2/OAR1/OAR2/DR/SR1/SR2/CCR/TRISE`；START/STOP/ACK 状态机 | **开漏**：只到 VSS，依赖网络里的上拉（缺上拉 → `E-Y3105`） | 1 I²C + 2 引脚 | 位时间事件 |
| `Can` | `MCR/MSR/TSR/RF0R/IER/BTR`；帧收发与过滤器 | TX 推挽、RX 高阻接收发器输出 | 1 CAN 控制器 | 位时间事件 |
| `Adc` | `CR1/CR2/SQR/SMPR/DR`；转换完成后 `EOC`；`DR` 读回**求解出的节点电压**量化值 | 模拟输入：高阻 + 采样电容 5 pF | 1 ADC 通道 | 转换时间事件 |
| `Dac` | `CR/DHR/`；输出写入 DOR | 模拟输出（连续量驱动） | 1 DAC 通道 | MMIO 写 |
| `Watchdog` / `Rtc` | `KR/PR/RLR/SR` 喂狗与超时复位；`CRL/CRH/CNT/ALRM` 影子寄存器与同步等待 | 均无引脚（RTC 需 LSE/LSI） | 各 1 个 | 定时器超时戳 / 秒事件 |
| `Usb.Device` | 端点寄存器、`ISTR`、缓冲描述表 | DP/DM 电学与主机模型（P2） | USB 控制器 | 帧事件（1 ms） |

**映射不到怎么办**（三条出口，按优先级）：

1. **型号确实没有该外设**（如 C8T6 无 DAC）→ 加载期报 `E-Y2002`，报文列出该型号可用实例与最接近的替代（如「用 `Pwm` 模拟 DAC 需显式声明 `approx: pwm`」）。
2. **型号有该外设但zhul-simulation没建模**（尚未实现的 kind）→ 固件一旦访问其区间即 `E-Y1011`（未建模外设），并在加载期给一条 `W-Y` 级「能力清单不完整」提示。**禁止**返回 0 让固件一路跑下去。
3. **型号声明该 kind 但该 kind 不被zhul-simulation认识**（zhul新增了 kind）→ 拒绝加载（`E-Y2006`，见 [00§6](00-术语与错误码表.md)），理由是 §1 的闭集纪律：zhul-simulation不认识的行为不能猜。

每个型号应当提供**能力清单**（它能满足哪些 kind、缺哪些），加载期一次报清；运行期报错只是兜底。反例：等到固件执行到 `I2C1->CR1` 才报 `E-Y1011`，用户已经调了半天时序。

## 7. 外设实例资源冲突

| 冲突 | 例子 | 码 | 检查时机 |
| --- | --- | --- | --- |
| 同一物理实例两用 | `USART1` 同时是 `Uart` 与 `Rs485` | `E-Y2003` | 加载/详细化网表 |
| 同一资源多路复用 | `EXTI0` 同时要 PA0 与 PB0；`DMA1_Ch5` 同时被 UART2_RX 与 SPI1_RX 要 | `E-Y2003` | 加载 |
| 共享定时器参数不一致 | `TIM3.CH1` 与 `TIM3.CH2` 要求不同 `PSC/ARR`（zhul同源规则 `E9204`） | `E-Y2003` | 加载 + 运行期写 `PSC/ARR` 时再查 |
| 型号能力不足 | 在 C8T6（无高级定时器）请求互补输出与死区；`PA9` 复用争用见 [09](09-引脚系统.md)§4 | `E-Y2003` | 加载 |

**与zhul码的区别**：zhul的 `E9204`/`E9110` 是**编译期**诊断，冲突信息来自同一构建中的声明；zhul-simulation有第二个来源——**运行期固件写寄存器**（固件可在运行中改 `CRL/CRH` 把自己从 UART 切成 PWM）。因此zhul-simulation的诊断报文必须同时给出「谁声明了它」和「哪条 MMIO 写触发了它」，并在 trace 里留 `resource_conflict` 事件。两者语义同源，报文不可照抄。

**禁止**：自动挑一个「更合理的」用户。挑错的那次会表现为「偶发不工作」，比直接报错难查得多。

## 8. 时钟树与可达性（E-Y2004）

时钟不是配置，是**约束**：它决定波特率、PWM 分辨率、超时精度是否可达。链路：
`HSI(8M)/HSE(8M) → PLL(×9) → SYSCLK(72M) → AHB ÷1 → APB1 ÷2 (PCLK1=36M) / APB2 ÷1 (PCLK2=72M)`，
其中 `USART2/3`、`I2C1/2`、`SPI2`、`TIM2-4` 在 PCLK1 上，`USART1`、`SPI1`、`TIM1`、`ADC1/2`、`GPIOx` 在 PCLK2 上。

| 检查 | 规则 | 违反 |
| --- | --- | --- |
| PLL 倍频 | 输出 ≤ 型号 `max_hz.sysclk`；倍频因子在允许集合 | `E-Y2004` |
| 分频范围 | APB1 ≤ 36 MHz、APB2 ≤ 72 MHz、AHB ≤ 72 MHz | `E-Y2004` |
| 外设可达频率 | 使用前 `RCC->xxxENR` 的对应位已置 1；`PCLK1` 上的定时器按其 `PSC` 得到 ≥ 定时器时钟（PCLK1 ×2） | `E-Y2004` |
| 波特率/比特率精度 | 用**可达时钟**反算 `BRR`/`BTR`，误差 > 2% → 报错并给最近可行值 | `E-Y2004` |
| 时钟源依赖 | LSE（32.768 kHz）缺失时用 RTC；HSI 精度不足却要用 USB/CAN | `E-Y2004`（不允许静默降级） |

**三种触发时机**：① `zs.toml` 的 `mcu.clock_hz` / 型号默认链在加载期校验；② 固件写 `RCC_CFGR` 时重新校验（PLL 配置错必须当场报，因为后续所有时间量都建立在它之上）；③ 写外设配置寄存器时按**当前可达时钟**校验一次（同一份配置在不同 `PSC` 下可能从合法变非法）。

**反例**：`clock_hz = 72000000` 但 `SystemInit` 里 PLL 只配到 ×4（32 MHz）。zhul-simulation若只信清单，UART 的位时间就全部算错，而现象是「波特率看起来对但帧错」。正确做法是**以固件写入的时钟树为准**，清单值只是「上电前/未经配置时」的默认。

## 9. 引脚复用矩阵与冲突

复用矩阵是「同一个物理引脚被两个 kind 占用」的判定基础（[09§4](09-引脚系统.md) 展开）。

| 判定 | 依据 | 结果 |
| --- | --- | --- |
| 两信号在同引脚上同为 `exclusive` | `alternate_functions[]` 的 `pin` 相同 | `E-Y2003`，附两个 kind 与两条占用来源 |
| 需要先释放调试占用 | `requires.debug_release`（如 `JTDI/JTDO/NJTRST/SWJ` 占 `PA13/PA14/PA15/PB3/PB4`） | 未释放就报 `E-Y2003`（真实器件事实，必须建模） |
| 输入通道可共享（ADC 多路） | 复用矩阵标 `shared` 且同一时刻只选一路 | 允许，但同一时刻选两路 → `E-Y2003` |
| 引脚不存在于该封装 | `pins[]` 的 `number` 为空且封装是 `through_hole` | `E-Y2002`（型号/封装事实，不是用户错误） |

## 10. SysTick 与 NVIC 归内核，不归外设

| 组件 | 地址 | 归属 | 型号描述提供什么 |
| --- | --- | --- | --- |
| `SysTick`（`CTRL/LOAD/VAL/CALIB`） | `0xE000E010` 起 | `zs-core`（[03§5](03-执行内核与镜像加载.md) 系统控制空间） | 时钟源与上限（可否 ÷8、最大 reload） |
| `NVIC`（`ISER/ICER/ISPR/ICPR/IABR/IPR`） | `0xE000E100` 起 | `zs-core` | 外部中断线数与 `nvic_prio_bits` |
| `SCB`（`VTOR/AIRCR/SHPR/ICSR`） | `0xE000E008`/`0xE000ED00` 起 | `zs-core` | 优先级分组策略与可用系统异常 |
| 外设中断使能 | `USART_CR1.RXNEIE` 等 | `zs-model` | 位域语义 |

**分工理由**：中断的进入/退出、优先级、尾链、栈压入是**内核语义**，外设只负责「置 pending」。反例：把 `SysTick` 当普通外设放进 `zs-model`，`03§6` 的异常处理链就要反过来依赖外设模型，形成循环依赖，快照的边界也会变糊。这条链的形状是：外设模型（tick）置 `SR.RXNE=1` → `nvic.set_pending(37)` → 内核取优先级最高者 → 压栈 → 从向量表取 PC。

## 11. 首个目标型号：STM32F103C8T6 落地说明

**为什么先做它**：① 目标三元组 `thumbv7m-none-eabi` 与zhul一致（[00§7](00-术语与错误码表.md)）；② 240 KB 级之外的最小完备集，20 KB RAM 让稀疏页实现暴露问题；③ zhul已有 SVD 生成先例与 `examples/blink` 产物可直接当验收夹具；④ 72 MHz + 三路 USART + 两路 I2C/SPI + 两路 ADC，足以覆盖首期全部 kind。**取舍**：不做 USB/RTC 的完整建模（只有寄存器与事件骨架），因为它们需要主机侧与晶振模型，收益低；不做 Flash 自编程的性能建模。

### 11.1 存储器与区间

| 区域 | 地址 | 属性 | 依据 |
| --- | --- | --- | --- |
| Flash | `0x0800_0000`–`0x0800_FFFF`（64 KiB） | 读；运行期写 → `E-Y1012`（`self_program` 未启用） | [03§2.3](03-执行内核与镜像加载.md) |
| SRAM | `0x2000_0000`–`0x2000_4FFF`（20 KiB） | 读写；栈越界 → `E-Y1013` | 同上 |
| 位带别名 | `0x2200_0000`–`0x23FF_FFFF`（SRAM）、`0x4200_0000`–`0x43FF_FFFF`（外设） | 读写，映射到对应位 | 型号能力 `has_bitband` |
| 外设 | `0x4000_0000`–`0x4002_3FFF` | 转外设模型；未建模 → `E-Y1011` | §6 |
| 系统控制空间 | `0xE000_E000` 起 | 内核处理 | §10 |

### 11.2 外设实例与时钟门控

| kind 映射 | 实例（基址） | 总线 / 门控位 | 寄存器要点 |
| --- | --- | --- | --- |
| `Gpio.*` | `GPIOA 0x4001_0800`、`GPIOB 0x4001_0C00`、`GPIOC 0x4001_1000` | APB2 / `RCC_APB2ENR.IOPAEN/IOPBEN/IOPCEN` | `CRL/CRH`（复位 `0x4444_4444`，输入浮空）、`IDR`、`ODR`、`BSRR`、`BRR`、`LCKR` |
| `Uart`/`Rs485` | `USART1 0x4001_3800`、`USART2 0x4000_4400`、`USART3 0x4000_4800` | USART1=APB2/`USART1EN`；USART2/3=APB1/`USART2EN`、`USART3EN` | `SR`（`TXE/TC/RXNE/ORE`，`RXNE` 读清）、`DR`、`BRR`、`CR1..3` |
| `Pwm`/`Timer.Capture` | `TIM1 0x4001_2C00`、`TIM2 0x4000_0000`、`TIM3 0x4000_0400`、`TIM4 0x4000_0800` | TIM1=APB2/`TIM1EN`；TIM2-4=APB1/`TIM2EN..TIM4EN` | `CR1`、`SR`、`CNT`、`PSC`、`ARR`、`CCR1..4`、`CCMR1/2`、`CCER`、`BDTR`（仅 TIM1） |
| `I2c.*` | `I2C1 0x4000_5400`、`I2C2 0x4000_5800` | APB1 / `I2C1EN`、`I2C2EN` | `CR1/CR2`、`DR`、`SR1/SR2`、`CCR`、`TRISE`、`OAR1/OAR2` |
| `Spi.*` | `SPI1 0x4001_3000`、`SPI2 0x4000_3800` | SPI1=APB2/`SPI1EN`；SPI2=APB1/`SPI2EN` | `CR1/CR2`、`SR`（`TXE/RXNE/BSY`）、`DR`（读清 `RXNE`） |
| `Adc` | `ADC1 0x4001_2400`、`ADC2 0x4001_2800` | APB2 / `ADC1EN`、`ADC2EN` | `SR`（`EOC` 读清）、`CR1/CR2`、`SQR1..3`、`SMPR1/2`、`DR` |
| `Watchdog` | `IWDG 0x4000_3000`、`WWDG 0x4000_2C00` | APB1 / 无门控位（IWDG 用 LSI） | `KR`、`PR`、`RLR`、`SR`；超时按 LSI 40 kHz 计 |
| `Can` / `Usb.Device` / `Rtc` | `CAN1 0x4000_6400`、`USB 0x4000_5C00`、`RTC 0x4000_2800` ⚠ 三处基址待与真实 SVD 核对 | APB1 / `CANEN`、`USBEN`、`BKPEN`+`PWREN` | 仅骨架：`MCR/MSR/TSR/RF0R/IER/BTR`（比特率需 HSE）、端点寄存器与 1 ms 帧事件、影子寄存器与秒事件 |

⚠ 标记的基址必须在接入真实 SVD 后核对再实现——zhul-simulation宁可缺一个实例，也不猜一个地址。

### 11.3 时钟树事实

| 项 | 值 | 对仿真的影响 |
| --- | --- | --- |
| 默认链 | HSE 8 MHz × PLL9 → SYSCLK 72 MHz，AHB ÷1、APB1 ÷2（36 MHz）、APB2 ÷1（72 MHz） | 周期→µs 的换算基数（[03§4](03-执行内核与镜像加载.md)） |
| 定时器时钟 | APB1 上的 TIM2-4 为 `PCLK1 × 2 = 72 MHz` | `PSC/ARR` 与 PWM 分辨率的可达性判定 |
| `SysTick` | 72 MHz，1 ms 中断 → `LOAD = 8999` | 内核服务，不作为外设；`every 1ms` 的 tick 来源 |
| `HSI` 精度 | 工厂校准，不能用于 USB/CAN | 缺 HSE 时请求 `Usb.Device` → `E-Y2004` |
| 波特率 | USART1（PCLK2=72 MHz）115200 → `USARTDIV = 39.0625`，`BRR = 0x271`，误差 0% | [05§4](../../zhul/docs/05-外设与协议.md) 要求的「>2% 报错」在此可判定 |

### 11.4 可用 kind 与不可用

| 可用 | 备注 |
| --- | --- |
| `Gpio.Output`/`Input`/`InputPullUp`/`OpenDrain`/`Exti` | 32 引脚中可用者约 30（`PA13/PA14` 被 SWD 占用，`PC13` 板载 LED 电流受限） |
| `Pwm`、`Timer.Capture` | TIM1–4；互补与死区**只有 TIM1** |
| `Uart`、`Rs485` | USART1（APB2，全功能含流控）、USART2/3（APB1） |
| `Spi.Master`/`Spi.Slave` | SPI1（APB2，36 MHz 上限在从模式）、SPI2（APB1） |
| `I2c.Master`/`I2c.Slave` | I2C1（PB6/PB7，需 4.7 kΩ 上拉）、I2C2（PB10/PB11） |
| `Adc` | ADC1/2，通道 0–17（`PC0..PC3` 等） |
| `Watchdog` | IWDG（LSI 40 kHz）、WWDG（PCLK1） |
| 不可用 | `Dac`（型号无，`E-Y2002`）；`Usb.Device`/`Rtc` 仅有骨架，未实现前按 §6 出口 2 报 `E-Y1011`；另需注意 C8T6 是 48 脚封装，PC0–PC15 并未全部引出 |

## 12. 诚实边界

不精确之处必须写进报告，不允许沉默：**时钟切换的稳定时间**（切换 `SW` 后立即生效，不建模稳定延时）、**外设写入到引脚电平的传播延迟**（同一虚拟时间点内生效，无 ns 级承诺）、**ADC 采样窗口与源阻抗**（只按理想采样电容建模）、**芯片勘误**（不建模，发现即列入 `docs/18-差异清单.md`）。

## 13. 本模块的错误码（全部取自 [00§6](00-术语与错误码表.md)）

| 码 | 触发 |
| --- | --- |
| `E-Y2001` | MCU 型号未知（附最接近的候选） |
| `E-Y2002` | 外设实例不存在于该型号（附可用实例与替代方案） |
| `E-Y2003` | 外设/资源/引脚复用冲突（附两个占用者与触发写） |
| `E-Y2004` | 时钟配置不可达（PLL/分频/波特率精度/时钟源缺失） |
| `E-Y2005` | 型号描述缺必填语义（`readback`/`access`/`requires`），或 `memory_overrides` 与型号矛盾 |
| `E-Y2006` | 型号声明了zhul-simulation不认识的 `kind`（zhul新增外设种类但zhul-simulation未跟进） |
| `E-Y1011` | 访问外设寄存器但无模型（§6 出口 2） |
| `E-Y1012` | 写只读区（Flash 运行期写） |

> `E-Y2005`/`E-Y2006` 是本模块在评审中提出、已登记进 [00-术语与错误码表.md](00-术语与错误码表.md)§6 的码。除此之外本模块不引用任何未登记的码；将来需要新码时同样**先登记再引用**（[_brief.md](_brief.md)§4）。

## 14. 实现顺序与验收

| # | 交付 | 验收（可执行） |
| --- | --- | --- |
| 1 | 型号描述加载 + 存储器/外设区间登记 | `stm32f103c8t6` 能装载 `examples/blink` 产物并打印区间表；请求 `USART3` 报 `E-Y2002` |
| 2 | GPIO 寄存器行为（`CRL/CRH/IDR/ODR/BSRR/BRR`） | 写 `BSRR[5]` 后 `ODR[5]==1` 且**读 `BSRR` 得 0**；写只读位无效果且记账 |
| 3 | 引脚 ↔ 节点桥接（接 [05§5](05-电气网络与求解器.md)） | 两个 GPIO 对拉得 1.65 V → `E-Y3104`；配置成输入时 `IDR` 来自求解结果，中间电平产生 `pin_unknown` |
| 4 | 时钟树与可达性 | PLL 配到 128 MHz 报 `E-Y2004`；USART1 115200 在 72 MHz 下误差 0%，在 36 MHz 下误差 >2% 报错并给最近可行值 |
| 5 | 定时器 + `Pwm` + SysTick | `TIM3.CH1` 1 kHz 与 `TIM3.CH2` 2 kHz 冲突报 `E-Y2003`；PWM 占空比在 trace 里以引脚电平序列可数 |
| 6 | 串口收发 + 中断路径 | 收一字节 → `SR.RXNE` 置位 → NVIC pending → `USART1_IRQHandler` 被调用；读 `DR` 清 `RXNE` |
| 7 | I²C/SPI/CAN 骨架 + 复用矩阵冲突 | `PA9` 同时要 `USART1_TX` 与 `TIM1_CH2` → `E-Y2003`；I²C 缺上拉 → `E-Y3105` |
| 8 | 型号包与 SVD 生成工具（`zs model svd`） | 用 [07-包与构建系统](../../zhul/docs/07-包与构建系统.md)§4 的最小子集 SVD 生成寄存器表，`--check` 能检出「生成后手改」 |

每一步验收都是「跑起来对照手算值」，与 [03§10](03-执行内核与镜像加载.md) 同一条纪律：**不接受「代码写完了」作为完成标准**。
