# local-cua

一个 Windows 平台下的 Computer Use Agent。

> [!WARNING]
> 本项目无法保证能正常工作，且作者不对其任何可能的使用后果负责。请谨慎使用。

## 使用方式

需要在设置中指定模型 API 端点：

* Main Model: 负责主要的逻辑处理与高层决策。
  * 推荐使用 gemini-3-flash 等支持视觉输入的高智力模型。可选择本地部署。
  * 若仅使用 Main Model，需要确保其支持 grounding 功能。
  * Main Model 必须支持 tool use 功能。

* Grounding Model: 暂不支持

设定模型后，开始对话前，需要设定要操作的目标窗口(暂不支持选择整块屏幕)。
