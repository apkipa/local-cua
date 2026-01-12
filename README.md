# local-cua

一个 Windows 平台下的 Computer Use Agent。

## 使用方式

需要在设置中指定模型 API 端点：

* Main Model: 负责主要的逻辑处理与高层决策。
  * 推荐使用 gemini-3-flash 等支持视觉输入的高智力模型。可选择本地部署。
  * 若仅使用 Main Model，需要确保其支持 grounding 功能。

设定模型后，开始对话前，需要设定要操作的目标窗口(暂不支持选择整块屏幕)。
