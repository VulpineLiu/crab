/**
 * 输入法（IME）相关的键盘事件判定。
 *
 * 中文 / 日文输入法在候选词上屏时会补发一个 Enter，用来「确认候选」而不是「提交表单」。
 * 这个 Enter 的 isComposing 为 true、keyCode 固定是 229，浏览器不同取值方式不一样，
 * 两个都判才靠得住。不挡住的话，拼音还没上屏就被当成提交，标签里塞进一串拼音，
 * 输入框同时被清空重绘，看着就是「中英文混打时失焦了」。
 */
export function isImeKeyEvent(event: {
  nativeEvent: { isComposing?: boolean }
  keyCode?: number
  which?: number
}): boolean {
  if (event.nativeEvent?.isComposing) return true
  const code = event.keyCode ?? event.which
  return code === 229
}
