// 发布版使用 Windows 子系统，避免额外弹出一个控制台窗口（debug 版保留控制台方便看日志）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // 升级助手模式：等旧进程退出、静默安装、再拉起新版本，不初始化界面
    if crab_lib::updater::run_helper_if_needed() {
        return;
    }
    crab_lib::run()
}
