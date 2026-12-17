//! Interface strings for the first-release languages.
//!
//! Every user-visible literal goes through here. English is the source
//! string: an unknown key falls back to it, so a missing translation can
//! never blank the interface.

use arca_core::Language;

/// Translates one static interface string.
pub fn tr(language: Language, english: &'static str) -> &'static str {
    match language {
        Language::En => english,
        Language::ZhCn => match english {
            "Discover" => "发现",
            "Library" => "软件库",
            "Updates" => "更新",
            "Tasks" => "任务",
            "Settings" => "设置",
            "Browse" => "浏览",
            "Manage" => "管理",
            "Early preview" => "早期预览",
            "Close" => "关闭",
            "Cancel" => "取消",
            "Done" => "完成",
            "Clear" => "清除",
            "Choose" => "选择",
            "Install…" => "安装…",
            "Update…" => "更新…",
            "Installed {version}." => "已安装 {version}。",
            "Installed {version}. The source lists this version as the newest one." => {
                "已安装 {version}。软件源列出的最新版本就是这一个。"
            }
            "Checking the installed state…" => "正在检查已安装状态…",
            "Runs winget upgrade for {id} in {source}. You will see the exact command and its agreement flags first." => {
                "对 {source} 中的 {id} 运行 winget upgrade。你会先看到确切的命令及其协议参数。"
            }
            "Installed {version}. This source is read-only in this build, so no update is offered." => {
                "已安装 {version}。此来源在当前版本中为只读，因此不提供更新。"
            }
            "Include" => "包含",
            "All" => "全部",
            "All sources" => "全部来源",
            "No result comes from this source." => "没有来自该来源的结果。",
            "↑↓ select · Enter open · Esc close" => "↑↓ 选择 · 回车打开 · Esc 关闭",
            "With updates" => "有更新",
            "Excluded" => "已排除",
            "No installation matches this filter." => "没有符合此筛选条件的安装。",
            "Exclude" => "排除",
            "Confirm install" => "确认安装",
            "Another maintenance operation is already running. Try again after it finishes." => {
                "另一个维护操作正在运行，请在其完成后重试。"
            }
            "Confirm update" => "确认更新",
            "Confirm uninstall" => "确认卸载",
            "Update now" => "立即更新",
            "Uninstall…" => "卸载…",
            "Check again" => "重新检查",
            "Open the official page" => "打开官方页面",
            "Dry maintenance pass" => "维护演练",
            "Clear cache" => "清除缓存",
            "Identity mappings" => "身份映射",
            "Mappings group exact package IDs from different sources under one app. Display names never group packages. Local groups in {path} take precedence over the bundled ones and are validated on load." => {
                "映射把来自不同来源的精确包 ID 归为同一个应用。显示名称从不用于分组。{path} 中的本地分组优先于内置分组，并在加载时校验。"
            }
            "bundled" => "内置",
            "local" => "本地",
            "No local mappings." => "没有本地映射。",
            "Reset local mappings" => "重置本地映射",
            "Identity mappings were not fully applied: {warning}" => {
                "身份映射未能完全应用：{warning}"
            }
            "No user profile directory was found; local mappings cannot persist." => {
                "未找到用户配置目录，本地映射无法持久化。"
            }
            "Local identity mappings removed." => "本地身份映射已移除。",
            "Local identity mappings could not be reset: {warning}" => {
                "无法重置本地身份映射：{warning}"
            }
            "Up" => "上移",
            "Down" => "下移",
            "Show" => "显示",
            "Hide" => "隐藏",
            "Simple" => "简单",
            "Advanced" => "高级",
            "Advanced mode — show package ids, providers and exact identity" => {
                "高级模式 — 显示包 ID、提供程序与精确身份"
            }
            "Earlier" => "更早",
            "When the window closes" => "窗口关闭时",
            "Tray mode keeps Arca available after the window is closed." => {
                "托盘模式会在窗口关闭后继续在通知区域运行 Arca。"
            }
            "Foreground" => "前台",
            "Tray" => "托盘",
            "Scheduled-task mode needs an explicit registration step and is not enabled in this build." => {
                "计划任务模式需要显式注册步骤，此版本尚未启用。"
            }
            "Closing the window keeps Arca in the notification area." => {
                "关闭窗口后 Arca 会留在通知区域。"
            }
            "The notification-area icon could not start: {message}" => {
                "通知区域图标无法启动：{message}"
            }
            "Later" => "更晚",
            "Automatic installation: Off" => "自动安装：关闭",
            "Automatic installation: On" => "自动安装：开启",
            "Always use this source" => "始终使用此来源",
            "Curated collections" => "精选合集",
            "The Store decides the version. Entitlement, account and region rules still apply, and Arca does not work around them." => {
                "版本由商店决定。授权、账户与区域规则同样适用，Arca 不会绕过它们。"
            }
            "Browse by tag" => "按标签浏览",
            "Tags come from each package's own manifest. WinGet publishes them; the other sources do not." => {
                "标签来自每个包自己的清单。WinGet 会发布标签，其他来源不会。"
            }
            "{source} · tag: {tag} · {packages} · the tag comes from the package's own manifest" => {
                "{source} · 标签：{tag} · {count} 个包 · 标签来自该包自己的清单"
            }
            "Editorial selections that reference exact, verified package ids. They are not popularity rankings." => {
                "由编辑挑选并引用经过验证的精确包 ID，并非热度排名。"
            }
            "Install source priority" => "安装来源优先级",
            "Automatic updates" => "自动更新",
            "Package managers" => "包管理器",
            "Interface" => "界面",
            "Language" => "语言",
            "Offline data" => "离线数据",
            "Preferences" => "偏好设置",
            "Window material" => "窗口材质",
            "Dark theme" => "深色主题",
            "Appearance" => "外观",
            "System" => "跟随系统",
            "Light" => "浅色",
            "Dark" => "深色",
            "Switch to dark theme" => "切换到深色主题",
            "Switch to light theme" => "切换到浅色主题",
            "Toggle sidebar" => "切换侧边栏",
            "Solid" => "纯色",
            "Acrylic" => "亚克力",
            "Mica" => "云母",
            "Source" => "来源",
            "Preferred source" => "首选来源",
            "Package id" => "包 ID",
            "Version" => "版本",
            "Publisher" => "发布者",
            "Installer SHA256" => "安装包 SHA256",
            "Open in Microsoft Store" => "在 Microsoft Store 中打开",
            "Open homepage" => "打开主页",
            "License" => "许可证",
            "Homepage" => "主页",
            "Description" => "描述",
            "Provider" => "提供程序",
            "WinGet" => "WinGet",
            "Store" => "应用商店",
            "Scoop" => "Scoop",
            "WinGet community" => "WinGet 社区",
            "Microsoft Store" => "Microsoft Store",
            "Ready · version not reported" => "就绪 · 未报告版本",
            "Missing" => "缺失",
            "Broken" => "异常",
            "Details are unavailable." => "详情不可用。",
            "Loading source details…" => "正在加载来源详情…",
            "Reading installed software…" => "正在读取已安装软件…",
            "Reading installed software from WinGet…" => "正在从 WinGet 读取已安装软件…",
            "Reading maintenance records…" => "正在读取维护记录…",
            "Checking installed software for updates…" => "正在检查已安装软件的更新…",
            "Checking…" => "检查中…",
            "The requested source is not offered for this app." => "该应用不提供所选来源。",
            "This app's preferred source is no longer offered." => "该应用的首选来源已不再提供。",
            "No offering belongs to a source in your priority list." => {
                "当前优先级列表中没有可用于该应用的来源。"
            }
            "This source is read-only in this build; no install action is offered." => {
                "此版本中该来源为只读，不提供安装操作。"
            }
            "No maintenance decision has been recorded yet. The updater writes one record per evaluated update." => {
                "尚未记录维护决策。更新程序会为每个评估过的更新写入一条记录。"
            }
            "No source reported an update. Automatic installation stays off until you turn it on." => {
                "没有来源报告更新。在你开启之前，自动安装保持关闭。"
            }
            "No operation has run in this session." => "本次会话尚未执行操作。",
            "Operation succeeded" => "操作成功",
            "Operation failed" => "操作失败",
            "Operation canceled" => "操作已取消",
            "Operation finished" => "操作已完成",
            "Operation unverified" => "操作结果未验证",
            "Operation did not run" => "操作未运行",
            "WinGet did not report any installations it attributes to its community source." => {
                "WinGet 未报告归属于其社区来源的安装。"
            }
            "Editorial" => "编辑精选",
            "Runs winget install for {} in {}. You will see the exact command and its agreement flags first." => {
                "将在此来源中运行 winget install {}。你会先看到确切命令及其协议参数。"
            }

            "WinGet does not report reliable progress here; the result is reconciled against installed state when it finishes." => {
                "WinGet 在此无法报告可靠进度；完成后会依据已安装状态进行核对。"
            }
            "WinGet installs, updates and removes software. Scoop installs and removes. The Store installs only." => {
                "WinGet 可安装、更新和移除软件；Scoop 可安装和移除；应用商店在本预览版只提供安装。"
            }
            "Search WinGet, Store and Scoop…" => "搜索 WinGet、应用商店与 Scoop…",
            "Search WinGet community, Microsoft Store and Scoop. Results are read-only observations; nothing is installed." => {
                "搜索 WinGet 社区、Microsoft Store 与 Scoop。结果仅为只读观察，不会安装任何内容。"
            }
            "Type a package name and press Enter." => "输入包名后按回车。",
            "Source priority applies to new installs and saves automatically." => {
                "来源优先级用于新安装，并会自动保存。"
            }
            "Preferences could not be loaded; factory priority is shown." => {
                "偏好设置未能加载；当前显示出厂优先级。"
            }
            "Preferences are read-only in this build." => "此版本中偏好设置只读。",
            "The exact command and its agreement flags appear before anything runs." => {
                "确切的命令及其协议参数会在执行前显示。"
            }
            "Install App Installer from Microsoft Store (product 9NBLGGH4NNS1)." => {
                "请从 Microsoft Store 安装应用安装程序（产品 ID 9NBLGGH4NNS1）。"
            }
            "Official per-user setup: Set-ExecutionPolicy RemoteSigned -Scope CurrentUser; irm get.scoop.sh | iex" => {
                "官方按用户安装：Set-ExecutionPolicy RemoteSigned -Scope CurrentUser；irm get.scoop.sh | iex"
            }
            "Prerequisite: nothing to sign in to; App Installer itself ships from Microsoft." => {
                "前提：无需登录；应用安装程序本身由 Microsoft 提供。"
            }
            "Prerequisite: App Installer, which Arca also uses to reach the Store." => {
                "前提：App Installer，Arca 也通过它访问 Store。"
            }
            "What changes: the App Installer package is installed or repaired for this device." => {
                "会改变什么：为本机安装或修复应用安装程序包。"
            }
            "Official step: open the Store page for product 9NBLGGH4NNS1 and choose Install." => {
                "官方步骤：打开产品 9NBLGGH4NNS1 的商店页面并选择安装。"
            }
            "Prerequisite: PowerShell 5.1 or later; no administrator rights are needed." => {
                "前提：PowerShell 5.1 或更高版本；不需要管理员权限。"
            }
            "What changes: only your own profile gets a scoop directory and a per-user execution policy." => {
                "会改变什么：只在你的用户配置文件中创建 scoop 目录，并设置当前用户的执行策略。"
            }
            "Official step: Set-ExecutionPolicy RemoteSigned -Scope CurrentUser; irm get.scoop.sh | iex" => {
                "官方步骤：Set-ExecutionPolicy RemoteSigned -Scope CurrentUser；irm get.scoop.sh | iex"
            }
            "Arca" => "Arca",
            "Another Arca process is already running a pass." => "另一个 Arca 进程正在执行维护。",
            "Automatic installation is off, so the pass recorded nothing." => {
                "自动安装已关闭，因此本次维护未记录任何内容。"
            }
            "Offline cache cleared." => "离线缓存已清除。",
            "Running a dry maintenance pass…" => "正在执行维护演练…",
            "Running {} on {}" => "正在对 {} 执行 {}",
            "Running {} on {}. WinGet cannot report reliable progress." => {
                "正在对 {} 执行 {}。WinGet 无法报告可靠进度。"
            }
            "Waiting for confirmation: {} {}." => "等待确认：{} {}。",
            "Waiting for confirmation: {}" => "等待确认：{}",
            "Install {}?" => "安装 {}？",
            "Installing {}…" => "正在安装 {}…",
            "Update check failed: {message}" => "更新检查失败：{message}",
            "Update check incomplete: {}" => "更新检查不完整：{}",
            "Updates are unavailable: {message}" => "更新不可用：{message}",
            "Inventory failed: {message}" => "库存读取失败：{message}",
            "Could not read installed software: {message}" => "无法读取已安装软件：{message}",
            "Task records are unavailable: {message}" => "任务记录不可用：{message}",
            "Task records unavailable: {message}" => "任务记录不可用：{message}",
            "Pass could not run: {error}" => "维护无法运行：{error}",
            "Pass failed: {error}" => "维护失败：{error}",
            "Operation did not run: {message}" => "操作未运行：{message}",
            "The operation did not run: {error}" => "操作未运行：{error}",
            "Preferences were not loaded: {warning}" => "偏好设置未加载：{warning}",
            "Offline results are unavailable: {warning}" => "离线结果不可用：{warning}",
            "Curated collections could not be loaded: {error}" => "精选合集加载失败：{error}",
            "No user profile directory was found; preferences will not persist." => {
                "未找到用户配置文件目录；偏好设置将不会保存。"
            }
            "No local app data directory was found; offline results are disabled." => {
                "未找到本地应用数据目录；离线结果已禁用。"
            }
            "Saved to {}. Source priority and the automatic-update policy save immediately." => {
                "已保存到 {}。来源优先级与自动更新策略会立即保存。"
            }
            "Window {start}–{end} · nothing excluded" => "时间窗 {start}–{end} · 无排除项",
            "Window {start}–{end} · {count} excluded package" => {
                "时间窗 {start}–{end} · {count} 个排除的软件包"
            }
            "Window {start}–{end} · {count} excluded packages" => {
                "时间窗 {start}–{end} · {count} 个排除的软件包"
            }
            "Source {} · {}" => "来源 {} · {}",
            " · offline: observed {}" => " · 离线：观测于 {}",
            "just now" => "刚刚",
            "{} min ago" => "{} 分钟前",
            "{} h ago" => "{} 小时前",
            "{} d ago" => "{} 天前",
            "{} cached searches · inventory {}" => "{} 条缓存搜索 · 库存{}",
            "cached" => "已缓存",
            "not cached" => "未缓存",
            "inventory cached" => "库存已缓存",
            "inventory not cached" => "库存未缓存",
            "results for" => "结果",
            "result for" => "结果",
            "updates reported" => "个更新",
            "source(s) failed" => "个来源失败",
            "recorded decisions" => "条已记录决策",
            "packages" => "个包",
            "curated:" => "精选：",
            "automatic installation off" => "自动安装关闭",
            "automatic installation on" => "自动安装开启",
            "Automatic installation is off." => "自动安装已关闭。",
            "This app is excluded from automatic updates." => "该应用已被排除在自动更新之外。",
            "Outside the maintenance window." => "不在维护时间窗内。",
            "The source reports no update." => "来源未报告更新。",
            "The installer needs an interactive answer." => "安装程序需要交互式响应。",
            "The update needs an elevation prompt." => "该更新需要提权确认。",
            "New source terms need the user's consent." => "新的来源条款需要用户同意。",
            "The app must be closed first." => "必须先关闭该应用。",
            "Arca cannot verify which manager owns this installation." => {
                "Arca 无法确认哪个管理器拥有该安装。"
            }
            "queued" => "排队中",
            "waiting" => "等待中",
            "running" => "运行中",
            "succeeded" => "已成功",
            "failed" => "已失败",
            "canceled" => "已取消",
            "unverified" => "未验证",
            "Pricing" => "定价",
            "Category" => "分类",
            "Store terms" => "商店条款",
            "Ready · {}" => "就绪 · {}",
            "WinGet is not installed for this user." => "此用户未安装 WinGet。",
            "Scoop is not installed for this user." => "此用户未安装 Scoop。",
            "checking sources…" => "正在检查来源…",
            "source health failed" => "来源健康检查失败",
            "unavailable" => "不可用",
            "broken" => "异常",
            "Searching \"{query}\"…" => "正在搜索“{query}”…",
            "Search for \"{query}\" failed: {message}" => "搜索“{query}”失败：{message}",
            "{source} · curated: {title} · {packages} · editorial selection, not a popularity ranking{skipped}" => {
                "{source} · 精选：{title} · {count} 个包 · 编辑精选，并非热度排名{skipped}"
            }
            " · {count} hidden package: {sources} unavailable" => {
                " · 已隐藏 {count} 个包：{sources} 不可用"
            }
            " · {count} hidden packages: {sources} unavailable" => {
                " · 已隐藏 {count} 个包：{sources} 不可用"
            }
            " · {count} source failed" => " · {count} 个来源失败",
            " · {count} sources failed" => " · {count} 个来源失败",
            "{count} results for \"{query}\"{unavailable}{cached}" => {
                "{count} 条结果：\"{query}\"{unavailable}{cached}"
            }
            "{count} result for \"{query}\"{unavailable}{cached}" => {
                "{count} 条结果：\"{query}\"{unavailable}{cached}"
            }
            "{count} WinGet-attributed installations{cached}" => {
                "{count} 个归属于 WinGet 的安装{cached}"
            }
            "automatic installation on · {window}" => "自动安装已开启 · {window}",
            "{count} update reported · {automatic}" => "{count} 个更新 · {automatic}",
            "{count} updates reported · {automatic}" => "{count} 个更新 · {automatic}",
            "{count} recorded decision" => "{count} 条已记录决策",
            "{count} recorded decisions" => "{count} 条已记录决策",
            "Running {kind} on {id}" => "正在对 {id} 执行 {kind}",
            "Running {kind} on {id}." => "正在对 {id} 执行 {kind}。",
            "{kind} {id}: {state}" => "{kind} {id}：{state}",
            "{records} · {action}" => "{records} · {action}",
            "{source} · {body}" => "{source} · {body}",
            "version unknown" => "版本未知",
            "{source} via {provider}" => "{source}（经 {provider}）",
            "observed by {provider}" => "由 {provider} 观测",
            "ownership unknown" => "归属未知",
            "user scope" => "用户范围",
            "machine scope" => "计算机范围",
            "scope unknown" => "范围未知",
            "{count} package" => "{count} 个包",
            "{count} packages" => "{count} 个包",
            "not reported by the source" => "来源未报告",
            "follows the global priority" => "遵循全局优先级",
            "Install {id}?" => "安装 {id}？",
            "Update {id}?" => "更新 {id}？",
            "Uninstall {id}?" => "卸载 {id}？",
            "Arca will remove this exact package from the device. The manager's own checks still apply." => {
                "Arca 将从本设备移除这个确切的软件包，软件管理器自身的检查仍然有效。"
            }
            "Source {source} · {offer}" => "来源 {source} · {offer}",
            "offers {version}" => "提供 {version}",
            "version not reported" => "版本未报告",
            "Runs scoop install for {id} from the {bucket} bucket. You will see the exact command first." => {
                "将通过 scoop 从 {bucket} bucket 安装 {id}。你会先看到确切的命令。"
            }
            "Arca will run scoop to change this package on the device. Scoop's own checks still apply." => {
                "Arca 将运行 scoop 来更改此包；Scoop 自身的校验仍然有效。"
            }
            "The exact manager command could not be built for this request." => {
                "无法为此请求构建确切的包管理器命令。"
            }
            "Runs winget install for {id} in {source}. You will see the exact command and its agreement flags first." => {
                "将在 {source} 中运行 winget install {id}。你会先看到确切命令及其协议参数。"
            }
            "Arca installs from the first eligible source below. Updates and uninstalls always use the source that owns the installation." => {
                "Arca 从下方第一个可用来源安装。更新与卸载始终使用拥有该安装的来源。"
            }
            "Automatic installation is off until you turn it on. Arca only updates software whose owning manager it has observed, inside the maintenance window, and skips anything that needs a prompt, new terms or a running app." => {
                "自动安装默认关闭。Arca 只在维护时间窗内更新它观测到由某个管理器拥有的软件，并跳过需要交互、新条款或需先关闭应用的项。"
            }
            "Arca uses the managers already on this device and never installs or repairs one on its own. When a manager is missing, its official steps appear here for you to run." => {
                "Arca 使用本机已安装的包管理器，绝不静默安装或修复：下方为官方步骤，由你自行执行。"
            }
            "Window {start}–{end} · {count} exact exclusions" => {
                "时间窗 {start}–{end} · {count} 个精确排除项"
            }
            "This build of Windows is {build}; Arca is tested on {minimum} and newer, so parts of it may not work." => {
                "此 Windows 版本为 {build}；Arca 只在 {minimum} 及更高版本上测试过，部分功能可能无法正常工作。"
            }
            "Ready · {version}" => "就绪 · {version}",
            "ready to update automatically from {from} to {to}" => "可从 {from} 自动更新到 {to}",
            "ready to update automatically once you turn installation on" => {
                "开启自动安装后可自动更新"
            }
            "{count} cached search · inventory {state}" => "{count} 条缓存搜索 · 库存{state}",
            "{count} cached searches · inventory {state}" => "{count} 条缓存搜索 · 库存{state}",
            "install" => "安装",
            "update" => "更新",
            "uninstall" => "卸载",
            "Waiting for confirmation: {kind} {id}." => "等待确认：{kind} {id}。",
            "Running {kind} on {id}. WinGet cannot report reliable progress." => {
                "正在对 {id} 执行 {kind}。WinGet 无法报告可靠进度。"
            }
            "{kind} {id}: {state}{message}" => "{kind} {id}：{state}{message}",
            "Scheduled mode runs the same checks without an open window." => {
                "计划模式在没有打开窗口时执行同样的检查。"
            }
            "Scheduled" => "计划",
            "Confirm" => "确认",
            "uninstall is not offered for this source" => "此来源不提供卸载",
            "{count} installed package{unavailable}{cached}" => {
                "已安装 {count} 个软件包{unavailable}{cached}"
            }
            "{count} installed packages{unavailable}{cached}" => {
                "已安装 {count} 个软件包{unavailable}{cached}"
            }
            "Check the task" => "检查任务",
            "Arca has not read the scheduled task yet." => "Arca 尚未读取计划任务。",
            "Reading Arca's scheduled task…" => "正在读取 Arca 的计划任务…",
            "Scheduled mode is selected, but no task is registered yet; nothing runs while Arca is closed." => {
                "已选择计划模式，但尚未注册任务；Arca 关闭时不会运行任何内容。"
            }
            "No Arca task is registered in Task Scheduler." => "任务计划程序中未注册 Arca 任务。",
            "Registered: {command} runs the worker at {time}." => {
                "已注册：{command} 将在 {time} 运行工作进程。"
            }
            "A task using Arca's name runs another program ({command}); Arca will not change it." => {
                "使用 Arca 名称的任务运行的是其他程序（{command}）；Arca 不会更改它。"
            }
            "Task Scheduler could not be read: {message}" => "无法读取任务计划程序：{message}",
            "This changes this Windows account's Task Scheduler:" => {
                "这将更改此 Windows 帐户的任务计划程序："
            }
            "Replace the registered task" => "替换已注册的任务",
            "Register scheduled updates" => "注册计划更新",
            "The worker path could not be resolved, so no task can be registered." => {
                "无法解析工作进程路径，因此无法注册任务。"
            }
            "The worker path could not be resolved, so no task was changed." => {
                "无法解析工作进程路径，因此未更改任务。"
            }
            "Remove the task" => "移除任务",
            "Task Scheduler accepted the registration." => "任务计划程序已接受注册。",
            "Arca's scheduled task was removed." => "Arca 的计划任务已移除。",
            "Task Scheduler refused the request: {message}" => "任务计划程序拒绝了请求：{message}",
            "Registering changes this Windows account's scheduled tasks. Arca creates only its own task, runs it as the current user, and never elevates it." => {
                "注册会更改此 Windows 帐户的计划任务。Arca 只创建自己的任务，以当前用户身份运行，且从不提升权限。"
            }
            "Daily at {time} · starts after a missed run · runs on battery · stops after 2 hours" => {
                "每天 {time} · 错过后会补跑 · 电池供电时也运行 · 两小时后停止"
            }
            "scheduler" => "计划任务",
            "WinGet · Store · Scoop" => "WinGet · 应用商店 · Scoop",
            "Bundled identity mappings were not applied: {error}" => {
                "内置身份映射未能应用：{error}"
            }
            "Local identity mappings were not applied: {error}" => "本地身份映射未能应用：{error}",
            "{planned} planned, {executed} executed (dry run)." => {
                "已计划 {planned} 个更新，已执行 {executed} 个（演练）。"
            }
            "Update check incomplete: {message}" => "更新检查不完整：{message}",
            "The exact command could not be built for this request." => {
                "无法为该请求构造确切的命令。"
            }
            "This manager installs whatever its source lists when the command runs; the version above is what it lists now." => {
                "这个管理器会安装命令运行那一刻来源列出的版本；上方的版本是它当前列出的。"
            }
            "Arca runs this command itself. This changes software on this device; the source's own checks still apply." => {
                "该命令由 Arca 直接执行。这会更改本机软件；软件源自身的检查仍然适用。"
            }
            "no user profile (changes last one session)" => "无用户配置（更改仅本次会话有效）",
            "{minutes} min ago" => "{minutes} 分钟前",
            "{hours} h ago" => "{hours} 小时前",
            "{days} d ago" => "{days} 天前",
            "installed {version}" => "已安装 {version}",
            "installed version not reported" => "未报告已安装版本",
            "No packages matched \"{query}\"." => "没有匹配“{query}”的软件包。",
            "dry run: the provider was not asked to update" => "演练：未要求提供程序执行更新",
            "Diagnostics" => "诊断",
            "The copied report lists source health, jobs, counts and warnings. User-profile paths are redacted; it never includes command lines or tokens." => {
                "复制的报告包含来源健康、任务、计数和警告。用户配置路径已脱敏，不会包含命令行或令牌。"
            }
            "Copy diagnostics" => "复制诊断信息",
            "Open Arca" => "打开 Arca",
            "Quit Arca" => "退出 Arca",
            "Arca — application store" => "Arca — 应用商店",
            "Diagnostics copied to the clipboard." => "诊断信息已复制到剪贴板。",
            "Update-all preview" => "全部更新预览",
            "{selected} update eligible, {skipped} skipped by policy." => {
                "有 {selected} 个更新符合条件，{skipped} 个被策略跳过。"
            }
            "{selected} updates eligible, {skipped} skipped by policy." => {
                "有 {selected} 个更新符合条件，{skipped} 个被策略跳过。"
            }
            "This is a preview only; each update still needs its own confirmation." => {
                "这只是预览；每个更新仍需单独确认。"
            }
            "Arca cannot tell whether an update needs a prompt, so automatic updates wait for manual handling." => {
                "Arca 无法判断更新是否需要交互，因此自动更新会等待手动处理。"
            }
            "Arca cannot tell whether this update needs a prompt." => {
                "Arca 无法判断此更新是否需要交互。"
            }
            other => other,
        },
    }
}

/// Renders `{name}` placeholders in an already translated template.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut text = template.to_owned();
    for (key, value) in values {
        text = text.replace(&format!("{{{key}}}"), value);
    }
    text
}

/// Selects the singular or plural template for a count.
///
/// English needs the distinction; Chinese does not, so both keys map to the
/// same translation there. An untranslated plural falls back to its own
/// English, which is why both variants must exist in the table.
pub fn plural(
    language: Language,
    singular: &'static str,
    many: &'static str,
    count: usize,
) -> &'static str {
    tr(language, if count == 1 { singular } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_release_language_translates_and_falls_back() {
        for language in arca_core::RELEASE_LANGUAGES {
            assert_eq!(
                tr(language, "Close"),
                if language == Language::ZhCn {
                    "关闭"
                } else {
                    "Close"
                }
            );
        }
        assert_eq!(
            tr(Language::ZhCn, "Not a known string"),
            "Not a known string"
        );
    }

    #[test]
    fn every_skip_reason_is_translated() {
        use arca_core::SkipReason;
        let reasons = [
            SkipReason::Disabled,
            SkipReason::UnknownOwnership,
            SkipReason::Excluded,
            SkipReason::OutsideWindow,
            SkipReason::NoAvailableUpdate,
            SkipReason::InteractiveInstaller,
            SkipReason::ElevationRequired,
            SkipReason::NewTerms,
            SkipReason::AppRunning,
            SkipReason::InteractionUnknown,
        ];
        for reason in reasons {
            assert_ne!(
                tr(Language::ZhCn, reason.message()),
                reason.message(),
                "missing zh-CN translation for {reason:?}"
            );
        }
    }

    #[test]
    fn fill_replaces_named_placeholders() {
        assert_eq!(
            fill(
                "Update check failed: {message}",
                &[("message", "no network")]
            ),
            "Update check failed: no network"
        );
    }
}
