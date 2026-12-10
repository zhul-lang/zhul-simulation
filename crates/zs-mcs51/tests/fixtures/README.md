# fixtures —— zhul 8051 后端产物的真实 HEX（受测夹具体）

这两个 `.hex` **不是手写测试数据**，是 zhul 仓库
`tools/onboard-8051.sh` 在 2026-11-16 用 `zl build --release --target stc/mcs51` 编出来的
**上板固件**（原本要给 STC8H8K64U 真板烧）；现在先由 zs-mcs51 在仿真里受测。

| 文件 | 来源 | bin 大小 | 用途 |
| --- | --- | --- | --- |
| `01-blink.hex` | zhul `examples` 同款 P3.4 翻转（无 `[clock]`，软件空转） | 126 B | 断言 GPIO 引脚事件（P3.4 交替翻转） |
| `02-pwm-breath.hex` | zhul `Pwm(hz = 1_000) on chip.p3_4` + 占空比 0→100→0 扫描 | 466 B | 断言 STC8H XFR 序列（`EAXFR`/`PS`/`CCMR4`/`CCER2`/`ENO4P`/`CCR4`/`EGR.UG`）与占空比扫描事件 |
| `03-uart-text.hex` | zhul `Uart(baud = 115_200) on chip.p3_1` + `console.write("ZL8051\r\n")` | 427 B | 断言 UART1 字节序列 = `ZL8051\r\n`（8 条 `UartTx` 事件） |
| `04-timer-every.hex` | zhul `every 1ms { led.toggle() }`（Timer0 模式 0/1T，重装 `A240H`，向量 `000BH`） | 80 B | 断言 5 ms 内 P3.4 翻转 4..=6 次、虚拟时间 ≈5 ms |
| `05-adc-irq-mv.hex` | zhul `Adc(irq = true)` + `read()` + `read_mv()`，两个判据分别点亮 P1.2/P1.3 | 483 B | 断言 ADC 完成中断（向量 `002BH`）派发、`read()` 就绪协议 raw=2048、`read_mv()`=1785 |
| `06-pwm-irq.hex` | zhul `Pwm(hz = 1_000, irq = true)`，每轮两次 `set()` ⇒ 更新事件；`irq_count() ≥ 3` 时点亮 P1.2 | 518 B | 断言 PWMA 更新中断（向量 `00D3H`）派发、`PWMA_IER(FEC4H).UIE` 写入 |
| `07-gpio-low.hex` | zhul `Gpio.Output on chip.p3_4` + `led.low()` + `loop {}`（稳态） | 78 B | 给**电路联合仿真**用：P3.4 推挽拉低 ⇒ 网表解出 ≈0.23 V / ≈9.3 mA |
| `08-uart-rx-echo.hex` | zhul `Uart(baud = 115_200)` + 非阻塞 `match console.read()` 回显 | 849 B | 断言 UART1 接收：注入 `AB` ⇒ `GOT 65` / `GOT 66` 两行 |
| `09-uart-rx-irq.hex` | zhul `Uart(baud = 115_200, rx_interrupt = true)`：ISR（0023H）搬字节进 XDATA 环形缓冲 | 932 B | 断言接收**中断** + 环形缓冲：注入 `AB` ⇒ 同样两行（覆盖 DPTR/MOVX） |
| `12-uart-tx-irq.hex` | `Uart(baud, tx_interrupt = true)` + `console.write("TX-IRQ\r\n")` | **已知缺陷钉住**：目前只出两个字节 `TT`（等 zhul 修好） |
| `11-input-readback.hex` | zhul `Gpio.Input on chip.p1_0` + `Gpio.Output on chip.p1_2`，先 `led.low()` 再 `if btn.is_high()` | 输入读回闭环用：外部上拉 ⇒ 读到高 ⇒ P1.2 先低后高 |
| `10-pwm-cc-irq.hex` | zhul `Pwm(hz = 1_000, cc_irq = true) on chip.p2_2`：每次 `set()` 产生 CC2IF（SR1.B2） | 490 B | 断言 **PWMA 比较中断**（00D3H）`irq_count() ≥ 2` 点亮 P1.2 |

## 可复现性（SHA-256，对 `app.bin`）

```
f6019244314b3c95888e10f99b3aee768923e1b08db5949f112d4e36f8e2c2e9  01-blink（126 B）
11eef8e5b5426a60a3d7eb8b8581c724c54c6e3ab301f2869c08b3eacf4726a0  02-pwm-breath（466 B）
```

对应 HEX 文件自身 SHA-256：

```
8cc4d02cee7d46f70de3bf1b6ec0d9842ee3a271fdd4de29bda18d95c06398b9  01-blink.hex
4ef77e11265b52bc44b42ed5226316ae4beae17ebb5cfe52cc60c24c23a2323f  02-pwm-breath.hex
007d65e2e344659e47ee3f6ccb3e53228fd340fe5ecab9a325720751a343ba32  03-uart-text.hex
b29b72d97b60fa5a131f120a761ce22d391a905d3ec1f90949bb6f754de93afe  04-timer-every.hex
792abfc9d9fc79fa4e07856d020c3c6e91ecae6217c27abe7debbc5d80dded26  05-adc-irq-mv.hex
9e1dd15071fd0e52fe14e98d2dd2bab03ee65709f274dd9905ffb2cc509cfd12  06-pwm-irq.hex
9e42998c0604b71762c0ad45848657ade4bdb250ad2b94eea0ce3ae570cac72c  07-gpio-low.hex
461dd618a3964166e06246302222ef2b85db903cc4e5ec5087a56c2cc57f93b7  08-uart-rx-echo.hex
1a5398638703cd2610fda98bf0e50000200a65e3f6a34d9102ebdb4306cc1889  09-uart-rx-irq.hex
23527741bc6c068d36560c5b85698646bf5d9fa64913510ed32d8a50e5c50623  10-pwm-cc-irq.hex
ddd9809b2ace5b8d3eacdb3ec986f888115e1c1cbcf506dd0292be0f46b1ce7a  11-input-readback.hex
707bb875667e9f05a27dfedb8fcb4625ceadea345aba2c21665adacff04e521b  12-uart-tx-irq.hex
```

对应 bin 的 SHA-256（前两条已在上表；后两条）：
`03-uart-text` bin 427 B、`04-timer-every` bin 80 B——bin SHA 未单独入库，HEX 的 SHA 已足以复现比对。

重新生成（zhul 仓库）：

```bash
cd <zhul>
ZL_HOME=/tmp/zhul-home tools/onboard-8051.sh    # 打印两个 app.hex 路径与自检结果
```

## 与真板的关系

- 仿真结论 **只是仿真级**：引脚 = 输出锁存、无电气求解、无中断派发、无 UART 逐位时序。
- 真板判据（1 kHz 频率、呼吸、示波器死区等）见 zhul 仓库 `docs/28-8051上板验证待办.md`
  的 T1/T2；上板时逐条对照本目录测试里的**期望事件**。
