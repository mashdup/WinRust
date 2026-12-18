<p align="center"><img src="assets/logo.svg" alt="WinRust" width="140"></p>

<h1 align="center">WinRust</h1>

<p align="center"><b>Windows를 더 가볍게.</b><br>작업 표시줄, 파일 탐색기, 파일 검색, 작업 관리자를 Rust로 다시 만들었습니다. Windows 네이티브 방식으로 작고 빠르게 동작합니다.</p>

<p align="center">
  <a href="https://github.com/Lemxy/WinRust/releases/latest"><img src="https://img.shields.io/github/v/release/Lemxy/WinRust?style=for-the-badge&logo=github&label=release&color=B7410E" alt="최신 릴리스"></a>
  <a href="https://github.com/Lemxy/WinRust/releases"><img src="https://img.shields.io/github/downloads/Lemxy/WinRust/total?style=for-the-badge&label=downloads&color=0078D4" alt="다운로드 수"></a>
  <a href="https://github.com/Lemxy/WinRust/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/Lemxy/WinRust/build.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=build" alt="빌드 상태"></a>
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-join-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord"></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D4?style=flat-square" alt="Windows 10 | 11 x64">
  <img src="https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/no-.NET%20%C2%B7%20Electron-6E5494?style=flat-square" alt=".NET 및 Electron 미사용">
  <img src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-555?style=flat-square" alt="라이선스">
  <a href="https://github.com/Lemxy/WinRust/stargazers"><img src="https://img.shields.io/github/stars/Lemxy/WinRust?style=flat-square&logo=github&color=E3B341" alt="스타"></a>
</p>

<p align="center">
  <a href="https://github.com/Lemxy/WinRust/releases/latest"><b>⬇ WinRust.exe 다운로드</b></a> ·
  <a href="#설치">설치</a> ·
  <a href="#설치되는-구성-요소">구성 요소</a> ·
  <a href="#커뮤니티">커뮤니티</a> ·
  <a href="https://discord.gg/5H4r7kBsxP">Discord</a>
</p>

<p align="center"><a href="README.md">English</a> | <a href="README.ru.md">Русский</a> | <a href="README.ja.md">日本語</a> | <a href="README.pt-BR.md">Português (Brasil)</a> | <a href="README.zh.md">简体中文</a> | <b>한국어</b></p>

![Ruby 테마의 WinRust 작업 표시줄과 설정 메뉴](docs/screenshots/taskbar.webp)

> [!WARNING]
> **먼저 확인하세요.** WinRust는 Windows Search를 끄고 작업 표시줄을 숨기며, 파일 탐색기를 셸에서 제외할 수 있습니다. 실행 파일은 코드 서명되지 않아 SmartScreen 경고가 표시될 수 있습니다. 설치 프로그램은 먼저 복원 지점 생성을 시도하지만(시스템 보호가 켜져 있을 때만, 24시간에 최대 한 번), 먼저 테스트용 PC나 가상 머신에서 사용해 보세요.
>
> **[GitHub Releases](https://github.com/Lemxy/WinRust/releases)에서만 다운로드하세요.** WinRust 공식 웹사이트는 없습니다. `winrust.com`은 공식 사이트가 아닙니다.

## WinRust의 장점

<table>
<tr>
<td width="33%" valign="top">⚡ <b>빠름</b><br>폴더 창은 420ms 대신 60ms에 열리고, C: 드라이브 전체 검색은 45ms가 걸립니다 (<a href="#벤치마크">측정 결과</a>).</td>
<td width="33%" valign="top">🪶 <b>가벼움</b><br>전체 셸의 메모리 사용량은 46MB입니다. explorer.exe는 366MB를 사용했습니다.</td>
<td width="33%" valign="top">🦀 <b>네이티브</b><br>.NET이나 Electron 없이 Win32 프로그램으로 구현했습니다.</td>
</tr>
<tr>
<td width="33%" valign="top">↩️ <b>되돌릴 수 있음</b><br>변경 전에 기존 값을 저장하고 제거 시 복원합니다. 한 번의 작업으로 모두 제거할 수 있습니다.</td>
<td width="33%" valign="top">🎨 <b>내 취향대로</b><br>Ruby, Terminal, Floating dock, Windows 98 등 8가지 스타일과 사용자 지정 색상을 지원합니다. 작업 표시줄을 화면 가장자리 어디에나 둘 수 있습니다.</td>
<td width="33%" valign="top">💬 <b>커뮤니티</b><br><a href="https://discord.gg/5H4r7kBsxP">Discord</a>에서 영어와 러시아어로 도움을 받을 수 있습니다.</td>
</tr>
</table>

## 미리 보기

| 실행(Win+R) | 파일 관리자 |
|---|---|
| ![최근 명령이 표시된 실행 창](docs/screenshots/run.webp) | ![Ruby 테마의 rust-explorer](docs/screenshots/explorer.webp) |

**작업 관리자** (러시아어 UI)

![작업 관리자](docs/screenshots/task-manager.webp)

## 설치

1. [최신 릴리스](https://github.com/Lemxy/WinRust/releases/latest)에서 `WinRust.exe`를 다운로드합니다 (Windows 10/11, x64).
2. 관리자 권한으로 실행합니다.
3. **Recommended**를 선택하고 **Install**을 누릅니다. 디스크 분석, 사진 뷰어, 설정이 설치되며 Windows의 어떤 것도 대체하거나 제거하지 않습니다. 나머지는 **Choose yourself**에서 고르세요. 목록은 **Shell**(작업 표시줄과 파일 탐색기 대체), **Replacements for Windows programs**(검색, 작업 관리자, 메모장, 계산기 등), **Apps that change nothing in Windows**, **Windows clean-up**의 네 구역으로 나뉩니다. 처음에는 현재 시스템 상태대로 체크되어 있습니다. 원하는 항목을 체크하고, 설치된 항목의 체크를 해제하면 제거됩니다. 구성 요소는 올바른 순서로 설치되며, 하나가 실패하거나 건너뛰어도 나머지 설치는 계속됩니다. 마지막 화면에서 구성 요소별 결과를 확인할 수 있습니다.

**먼저 체험해 보기:** 아무 구성 요소도 설치되지 않은 상태라면 첫 화면에서 **Try for 15 minutes without installing**을 선택할 수 있습니다. 작업 표시줄, 시작 메뉴, 빠른 설정이 임시 폴더에서 15분 동안 실행된 뒤 종료되고 Windows 작업 표시줄이 돌아옵니다. 아무것도 설치되지 않습니다.

Windows Search는 선택 사항입니다. Windows Search 서비스가 없는 경량 Windows(예: 디블로트된 LTSC 이미지)에서는 경고를 표시하고 해당 단계만 건너뜁니다.

UAC에서 **다른 관리자 계정**의 암호를 입력하더라도 시작 프로그램, 예약 작업, PowerShell 프로필, 검색 권한 등 사용자별 설정은 로그인한 사용자에게 적용됩니다. 설치 프로그램이 로그인 사용자를 확인하지 못하면 변경을 시작하기 전에 중단합니다.

**자동 업데이트:** 최초 설치 후 `WinRust-update` 예약 작업이 SYSTEM 권한으로 UAC 확인 없이 부팅 시와 하루 한 번 최신 릴리스를 확인합니다. 새 `WinRust.exe`(릴리스에서 별도로 제공하는 프로그램이 있으면 해당 프로그램도)를 다운로드하고 프로젝트 키로 서명된 매니페스트와 대조합니다. 변조되었거나 서명되지 않은 릴리스는 거부됩니다. 새 `WinRust.exe`는 내장된 버전과 다른 설치 프로그램만 교체합니다. 이미 설치된 파일만 교체하며, 실행 중인 프로그램은 다음 실행(로그인 또는 재부팅) 때 새 버전으로 전환됩니다. 로그: `%ProgramData%\plugin-launcher\install.log` (`autoupdate:`로 시작하는 줄). 자동 업데이트를 끄려면 작업 스케줄러에서 `WinRust-update` 작업을 비활성화하세요. **Remove WinRust**를 실행하면 이 작업도 삭제됩니다.

**수동 업데이트:** 릴리스 페이지에서 새 `WinRust.exe`를 다운로드해 관리자 권한으로 실행한 뒤 첫 화면에서 **Update…**를 누르세요. 설치된 구성 요소가 모두 체크되어 있으니 그대로 둘 항목만 체크를 해제하고 **Update**를 누르면 됩니다. 설정과 저장된 Windows 원래 값은 유지됩니다.

설치 프로그램의 화면 모서리에서 언어를 선택할 수 있습니다. 영어, 러시아어, 일본어, 브라질 포르투갈어, 중국어 간체, 체코어, 스페인어, 독일어, 프랑스어, 터키어, 중국어 번체, 한국어를 지원합니다. 한국어 번역이 없는 문자열은 영어로 표시됩니다. 작업 표시줄의 톱니바퀴(**Bar settings → Language**)와 rust-settings의 개인 설정(**Interface language**)에서도 언어를 바꿀 수 있습니다. 선택한 언어는 `%ProgramData%\WinRust\lang.txt`에 저장됩니다 (`en`, `ru`, `ja`, `pt`, `zh`, `cs`, `es`, `de`, `fr`, `tr`, `zh-TW`, `ko`). 실행 중인 WinRust 프로그램은 재시작 없이 1초 이내에 언어를 전환합니다. 메뉴나 열 제목처럼 창을 열 때 만들어지는 일부 텍스트는 해당 창을 다시 열어야 반영됩니다.

## 백신 경고

일부 백신(Kaspersky, ESET, VirusTotal의 몇몇 엔진)이 `WinRust.exe`를 탐지하거나 압축을 푼 프로그램 하나를 삭제할 수 있습니다. 이는 휴리스틱 추정이며 알려진 악성 코드 시그니처가 아닙니다. WinRust가 의심스러워 보이는 이유는 다음과 같습니다.

- exe에 아직 코드 서명이 없습니다.
- 프로그램들을 파일 하나에 담아 두었다가 설치할 때 풉니다.
- 셸 대체 프로그램이 해야 하는 일을 합니다: 예약된 작업으로 로그인 시 프로그램을 시작하고, Win 키 단축키를 감지하고, 파일 탐색기와 Windows 검색을 중지합니다.

다운로드한 파일 확인 방법:

- `Get-FileHash WinRust.exe` 값이 같은 릴리스의 `manifest.txt`에 있는 해시와 같아야 합니다(프로젝트 키로 서명되었으며 자동 업데이트도 같은 파일을 확인합니다).
- 모든 소스는 이 저장소에 있고, CI가 푸시할 때마다 빌드하고 테스트합니다.

설치 프로그램이 파일이 제거되었다고 알리면 백신이 가져간 것입니다. 격리 보관소에서 복원하고 제조사에 오탐으로 신고해 주세요(대부분 웹 양식이 있습니다).

## 제거

- 설치 프로그램 첫 화면의 **Remove WinRust**를 누르면 Windows Search, 작업 표시줄, 파일 탐색기, 서비스 설정을 되돌립니다.
- 설치 프로그램이 없는 경우(예: 백신이 삭제한 경우) **설정 → 앱 → 설치된 앱 → WinRust → 제거**를 실행하면 동일하게 제거됩니다.
- 플러그인 하나만 제거하려면 `plugin-launcher uninstall <plugin>`을 사용하세요 ([명령줄](#명령줄) 참고).
- **작업 표시줄이나 바탕 화면이 보이지 않게 된 경우:** Ctrl+Alt+Del → 작업 관리자 → 새 작업 실행 → `explorer.exe`를 입력한 다음 설치 프로그램에서 **Remove WinRust**를 누르세요.

제거 시 `rust-explorer`는 설치 전에 저장한 서비스 시작 값과 `svchost` 그룹 임계값을 복원합니다. 시작 설정이 변경된 서비스는 변경 전 실행/중지 상태도 복원합니다. 오래된 설치에서는 저장된 값만 복원할 수 있습니다.

## 설치되는 구성 요소

| 플러그인 | 기능 | Windows 변경 사항 |
|---|---|---|
| **rust-search** | 모든 NTFS 드라이브의 파일 검색, Alt+Space. topbar와 함께 사용하면 Win+R로 실행 모드가 열립니다. 실행 기록, 폴더 자동 완성(Tab), Ctrl+Shift+Enter로 관리자 권한 실행을 지원합니다. Win+S와 Win+Q로도 검색할 수 있습니다. 검색 결과 위에 계산기(`2+2*2`, Enter를 누르면 복사), 이름으로 찾는 Windows 도구 및 설정, `kill <name>` 프로세스 종료, 모드 명령을 표시합니다. 시작 메뉴 상단에 **모드 스토어**가 고정됩니다 (`mods`를 입력해도 열림). 커뮤니티 모드는 단축키, 검색 명령, 타이머, 창/배터리/클립보드 반응, 작업 표시줄 위젯, 텍스트 확장 등을 지원합니다. 샌드박스에서 실행되며 설치 전 권한을 표시합니다. 검토 및 서명된 모드에는 **✓ Checked by a moderator** 표시가 붙습니다 ([직접 만들기](mods/README.md)). 파일 내용 검색: `text:phrase *.rs C:\folder` (확장자와 폴더는 생략 가능, 기본값은 사용자 프로필). 일반 텍스트, PDF, Office 문서를 읽으며 최근에 변경한 파일부터 검색합니다. 백그라운드 색인은 없습니다. 첫 검색은 파일을 읽어야 해서 몇 분이 걸릴 수 있고(백신이 열 때마다 검사), 이후에는 몇 초면 됩니다. 기억한 내용은 `%LOCALAPPDATA%\rs-search\content.bin`에 저장됩니다(파일 수십만 개에 수백 MB). | Windows Search 서비스를 비활성화하고 SearchHost.exe를 차단하며 작업 표시줄 검색 상자를 숨깁니다. |
| **rtaskmgr-win32** | 작업 관리자 (Ctrl+Shift+Esc로 실행). **rs-du** 디스크 정리 도구도 설치합니다. **Speed** 페이지에는 선택적으로 켜고 끌 수 있는 되돌릴 수 있는 기능이 있습니다. 게임/작업 프로필(백그라운드 서비스와 런처 중지, 동기화 앱 종료 및 재시작), 게임 모드 중 CPU 코어를 계속 사용하는 백그라운드 프로그램의 효율 모드 적용, 메모리 대기 목록 즉시/자동 정리, Windows 시작 메뉴·위젯·Phone Link 프로세스 차단, 타사 업데이트 프로그램 대신 주간 `winget upgrade`, 빌드 캐시와 게임 라이브러리에 대한 Defender 제외, 더 빠른 NTFS(마지막 액세스 시간 및 8.3 이름 미사용), 광고 차단 hosts 파일, 백그라운드 작업 감소(Store 앱 백그라운드 실행 제한, P2P 업데이트 공유 및 시작 지연 해제), 가상화 기반 보안/메모리 무결성 끄기(게임 성능이 향상되지만 커널 보호가 약해지며 실행 전 확인). **Startup**에는 로그인/부팅 작업과 타사 자동 시작 서비스, 최근 부팅에서의 지연 시간이 표시됩니다(Windows 부팅 로그 사용). **What's slow**에는 드라이버 시간(DPC/인터럽트), 응답 없는 창, 느린 디스크 및 부팅 시간이 표시됩니다. | `taskmgr.exe` 실행이 이 프로그램으로 연결됩니다(시스템 파일은 수정하지 않음). |
| **topbar** | 창 목록, 시계, 볼륨, 알림 팝업이 있는 Windows 11 스타일 작업 표시줄입니다. Explorer 없이 동작합니다. 검색, 작업 보기, 설정 버튼 숨기기, 넓은 검색창, 글자 크기, 터치 키보드 버튼을 지원합니다. 앱 행 가운데 정렬, 모니터별 창 표시, 여러 창 클릭 미리 보기, PrtSc 영역 캡처, Alt+Tab 호버 및 스토어 배너 숨기기 기능이 있습니다. 알림을 클릭하면 전체 내용을 표시하고 네트워크 목록에서 VPN 버튼을 사용할 수 있습니다. | 기본 작업 표시줄을 숨깁니다. **reshell**도 설치합니다(바로 가기: Win+Ctrl+1/2/3 및 Win+`으로 가상 데스크톱 전환, Win+1..9로 작업 표시줄 앱 실행, Win+D 바탕 화면 표시, Win+I 설정 열기, Win+E 파일 관리자 열기. topbar가 종료되면 작업 표시줄 복원). **rs-du**와 PowerShell 프로필 설정도 포함됩니다 (`zoxide`, `grep`=rg, `ll`=eza, `cat`=bat; 해당 도구가 없으면 아무 작업도 하지 않음). 톱니바퀴 또는 작업 표시줄 우클릭 메뉴의 **Bar settings**에서 테마/색상, 저장된 테마, 위치/크기, 버튼, 창/알림, 언어, 초기화를 설정할 수 있습니다. 변경 사항은 즉시 적용되며 키보드(화살표, Enter, Tab, Esc)로 조작할 수 있습니다. 앱 버튼을 드래그해 순서를 바꿀 수 있습니다. 시작 메뉴는 폴더 기준으로 앱을 그룹화하고 고정 앱을 위에 표시합니다. 넓은 검색창이 켜져 있으면 검색 결과가 창 위에 표시됩니다. CPU/메모리 위젯, 보조 모니터별 알림 영역 아이콘, 창을 드래그하는 동안 가운데 클릭해 다음 모니터로 이동하는 기능도 있습니다. |
| **rust-explorer** | 탭을 지원하는 파일 관리자입니다. 왼쪽 창에 바탕 화면, 휴지통, WSL, OneDrive가 표시됩니다. 터미널/VS Code에서 열기, 여러 폴더를 하나의 창에서 열기, 휴대폰과 파일 복사 기능을 제공합니다. 자체 복사 기능(SSD에서 여러 파일 동시 복사, 대용량 파일 비버퍼링 복사, 상태 줄 진행 표시), 우클릭 **Compress to ZIP**(모든 코어 사용)/**Extract here**(ZIP 및 7z), ZIP 파일 열기(탐색, 파일 복사, 바로 열기)를 지원합니다. 일반 폴더(다운로드, 문서, 바탕 화면, 사진, 음악, 동영상 및 고정 폴더)에서 **Show in folder**를 누르면 창이 열려 있지 않아도 파일을 선택합니다. 마우스 뒤로/앞으로 버튼도 동작합니다. 바탕 화면 우클릭으로 아이콘/글자를 숨기거나 크기를 바꾸고 디스플레이 설정 및 개인 설정을 열 수 있습니다. 바탕 화면 및 폴더 메뉴에서 해당 위치의 cmd 또는 관리자 권한 PowerShell을 열 수 있습니다. 휴대폰과 카메라가 이동식 장치에 표시됩니다. | 폴더와 드라이브를 이 프로그램에서 엽니다. **Windows Explorer 셸을 대체**하며 topbar가 종료되면 복원됩니다. 새로 설치할 때 백업 가능한 경우 InventorySvc 및 DoSvc 시작 설정과 `svchost` 그룹 임계값을 조정합니다. topbar가 필요합니다. |
| **rust-explorer-app** | 일반 Windows 작업 표시줄을 유지하면서 쓸 수 있는 파일 관리자입니다(시작 메뉴의 "WinRust Explorer"). topbar는 필요하지 않습니다. **Choose yourself**의 Apps that change nothing in Windows 구역에서 선택할 수 있습니다. | 프로그램 파일과 바로 가기 외에는 변경하지 않습니다. |
| **wiztree** | 디스크 사용량을 시각화합니다(시작 메뉴의 "WinRust Disk"). | 프로그램 파일과 바로 가기 외에는 변경하지 않습니다. |
| **photoview** | 빠른 사진 뷰어입니다. | "연결 프로그램" 목록에 추가되지만 기본 앱으로 바꾸지는 않습니다. |
| **wintools** | 자체 메모장, 계산기, 레지스트리 편집기, 이벤트 뷰어, 장치 관리자, 디스크 관리, 플레이어, 알림 팝업. 포맷, 크기 조정, 삭제는 시스템이 아닌 볼륨만 가능하며 알림은 자체 알림만 | 선택한 WinRust 스타일을 따름. 메모장, 계산기, regedit, 이벤트 뷰어, 장치 관리자, 디스크 관리, Windows Media Player를 IFEO로 대체하며 제거하면 복원 |
| **rust-settings** | Rust로 만든 설정 앱입니다. 디스플레이(해상도, 주사율), 사운드(볼륨), 전원 관리 옵션과 디스크 공간, 앱별 볼륨 및 장치 선택, 야간 모드, 드래그 방식 디스플레이 배치, 네트워크 어댑터, 모든 어댑터의 Wi-Fi(암호 또는 802.1X), VPN 및 프록시, 모바일 핫스팟(이름/암호), Bluetooth, 앱, Windows Update, 디스크 정리, 테마, 정보 등을 제공합니다. **Right-click menu** 페이지에서 프로그램이 우클릭 메뉴에 추가한 항목을 끌 수 있으며, 파일 관리자를 다시 시작하면 적용됩니다. Bluetooth 파일 전송, 어댑터별 송수신 데이터, 설치 크기/날짜가 포함된 프로그램 목록도 볼 수 있습니다. **보안** 페이지는 바이러스 백신과 방화벽 상태를 보여 주고 빠른 검사, 전체 검사, 폴더 검사와 바이러스 정의 업데이트를 실행하고 최근 탐지 항목과 SmartScreen, 메모리 무결성, 보안 부팅, TPM 상태를 보여 줍니다. 보호를 끄려면 Windows 창이 열립니다. | 프로그램 파일과 바로 가기 외에는 변경하지 않습니다. Win+I와 작업 표시줄 메뉴에서 Windows 설정 대신 이 창을 엽니다(일부 드문 페이지는 여전히 Windows 설정을 엽니다). |
| **debloat** | 원격 분석, 진단, Copilot, Recall, 시작 메뉴 광고, Edge 백그라운드 실행을 끕니다. | 서비스 및 레지스트리 정책을 변경하며 이전 값을 저장하고 제거 시 복원합니다. **명령줄 전용:** `install debloat --yes` |
| **purge** | Tiny11처럼 Clipchamp, News, Weather, Xbox 오버레이, Teams, Cortana, Widgets, Skype 등 기본 제공 앱과 원격 분석 작업을 제거합니다. | **되돌릴 수 없습니다.** 모든 사용자와 Windows 이미지에서 앱을 제거하지만 Store, 설정, 시작 메뉴, 런타임은 유지합니다. 먼저 `purge.exe`를 실행하면 제거할 항목만 표시합니다. **명령줄 전용:** `install purge --yes` (OneDrive 및 Edge: `purge.exe --apply --onedrive --edge`) |

모든 변경 사항은 되돌릴 수 있습니다. 제거하면 변경 전 값으로 복원합니다.

## 스타일

작업 표시줄 왼쪽의 톱니바퀴로 **Bar settings**를 엽니다. **Theme** 페이지에서 고른 스타일은 작업 표시줄, 파일 관리자(rust-explorer), 검색 창(Alt+Space)에 즉시 적용됩니다.

| 스타일 | 모양 |
|---|---|
| **Normal** | 파란색 Windows 11 스타일, 화면 아래쪽 작업 표시줄 |
| **Terminal** | 검은 배경에 초록색, Consolas 글꼴, 각진 모서리 |
| **Floating dock** | 화면 가운데의 알약 모양 작업 표시줄. 최대화된 창은 화면 전체를 사용하며 도크는 창 위에서 숨겨졌다가 화면 아래쪽 가장자리에서 다시 나타납니다. |
| **Tiling** | 위쪽의 얇은 작업 표시줄, 호박색 강조색, Normal과 같은 둥근 모서리. "Tile the windows"로 창을 나란히 배치합니다. |
| **White road** | 아이보리색과 금색. 작업 표시줄, 패널, rust-settings 뒤에 옅은 저폴리곤 삼각형과 금색 선이 표시됩니다. |
| **Ruby** | 짙은 가넷색과 밝은 루비 강조색. 작업 표시줄과 패널 뒤에 부드러운 수직 그라데이션과 은은한 광택이 표시됩니다. |
| **Windows 98 (베타)** | 고전적인 회색과 남색 강조색, 각진 모서리, Tahoma. 아직 3D 입체 효과는 없으며 색상, 모서리, 글꼴만 적용합니다. |
| **Windows 7 (베타)** | 흰색 글자의 Aero풍 반투명 파란색 |

설정 창에서 작업 표시줄 위치(아래/위/왼쪽/오른쪽), 아이콘만 표시되는 측면 작업 표시줄과 패널 위치, 아이콘 크기, 자동 숨김을 설정할 수 있습니다. Ctrl+Alt+T로 열린 창을 타일 형태로 배치합니다.

선택한 스타일은 `%ProgramData%\WinRust\style.txt`에 저장됩니다.

## 벤치마크

한 대의 PC에서 측정한 결과입니다(Windows 11 IoT Enterprise 10.0.26300, RTX 4060 Laptop, NTFS). 정확한 보장값이 아니라 대략적인 비교로 봐 주세요.

| 항목 | Windows | WinRust | 차이 |
|---|---|---|---|
| 파일 검색 (C: 전체의 rust-search와 한 폴더의 `dir /s` 비교) | 8,340ms | 45ms | **185배** · 99.5% 빠름 |
| PowerShell `Get-ChildItem -Recurse`와 비교 | 16,200–28,600ms | 45ms | **360–636배** · 99.7–99.8% 빠름 |
| 폴더 창 열기 (rust-explorer, 5회 측정 중앙값) | 420ms | 60ms | **7배** · 86% 빠름 |
| 셸 메모리 (topbar + rust-explorer + rs-shell + reshell과 explorer.exe 비교) | 366MB | 46MB | **8배** · 87% 적음 |
| 검색 인덱스 포함 (53MB) | 366MB | 99MB | **3.7배** · 73% 적음 |
| 파일 관리자 실행 파일 크기 (ZIP/7z 포함) | 3,280KB | 1,284KB | **2.6배** · 61% 작음 |
| 작업 관리자 실행 파일 크기 | 5,791KB | 1,186KB | **4.9배** · 80% 작음 |
| 작업 표시줄 유휴 CPU (코어 하나 기준) | 0.00–0.10% (explorer) | 0.05–0.10% | 비슷함 |
| 작은 파일 5,000개, 약 160MB 복사 (rust-explorer의 IFileOperation과 자체 복사 비교) | 16.3초 | 2.3초 | **7배** · 86% 빠름 |
| 1GB 파일 하나 복사 | 0.58초 | 0.60초 | 비슷함 |
| 같은 5,000개 파일을 ZIP으로 압축 (`Compress-Archive`와 rust-explorer 비교) | 48.4초 | 0.75초 | **64배** · 98% 빠름 |

요약: 크기/속도 테스트에서는 **61–99% 빠르거나 작고**, 유휴 CPU와 대용량 파일 하나 복사 성능은 비슷합니다. 주의할 점: rs는 미리 만들어 둔 MFT 인덱스를 검색하므로 메모리 53MB를 사용합니다. 반면 `dir`와 PowerShell은 디스크를 처음부터 순회합니다. 측정 중 explorer.exe 창이 열려 있어 메모리 절감 폭이 다소 크게 보일 수 있습니다. Windows Search 및 기본 작업 관리자와는 비교하지 않았습니다. 복사 및 ZIP 테스트(`cargo test -p rust-explorer --release bench -- --ignored`)는 방금 기록한 데이터를 대상으로 한 번만 실행해 양쪽 모두 메모리 캐시에서 읽었습니다. 파일마다 별도 코어에서 압축하므로 WinRust ZIP은 약간 더 컸습니다(0.9MB 대 0.7MB).

### 백그라운드 부하

이벤트 기반으로 재작업한 v0.5.7 전후에 같은 PC에서 측정했습니다. 유휴 바탕 화면에서 60초 동안 사용한 CPU 시간(프로세스 `TotalProcessorTime`), 전용 메모리와 핸들 수입니다. "이전"은 재작업 직전에 설치된 빌드입니다.

| 프로그램 | 재작업 전 유휴 CPU | 재작업 후 유휴 CPU | 전용 메모리 전 | 후 | 핸들 전 | 후 |
|---|---:|---:|---:|---:|---:|---:|
| topbar | 6.3ms/s (코어의 0.63%) | 0.5ms/s (0.05%) | 9.2MB | 7.7MB | 459 | 426 |
| rs-launcher (Alt+Space, 숨김 상태) | 6.3ms/s (0.63%) | 0 | 12.7MB | 1.4MB | 800 | 110 |
| rs-shell | 2.1ms/s (0.21%) | 0 | 1.2MB | 1.3MB | 95 | 102 |
| rs (검색 인덱스 서비스) | 0 | 0.26ms/s | 59.6MB | 56.7MB | 70 | 70 |

변경 사항: 작업 표시줄은 0.5초마다 창 목록을 다시 조회하는 대신 창 이벤트를 따르고, 매 프레임 배경을 그리는 대신 한 번 그립니다. rs-launcher는 2초마다 전체 프로세스 목록을 새로 고치지 않으며, rs-shell은 `reg.exe` 실행과 프로세스 스냅샷 수집을 중단했습니다. 위 표의 작업 표시줄 유휴 CPU 수치는 이 재작업 전에 다른 방식으로 측정한 값입니다.

## 커뮤니티

<p align="center">
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-WinRust%20community-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" height="42"></a>
</p>
<p align="center">질문, 도움, 아이디어, 설정을 공유하고 사용자 및 개발자와 영어 또는 러시아어로 대화할 수 있습니다.</p>

- **버그를 발견했거나 기능을 제안하고 싶으신가요?** [이슈를 등록하세요](https://github.com/Lemxy/WinRust/issues/new). Windows 버전과 설치된 플러그인을 적어 주세요. 설치 프로그램 문제라면 `%ProgramData%\plugin-launcher\install.log`의 마지막 부분도 첨부해 주세요. 영어와 러시아어로 작성할 수 있습니다.
- **풀 리퀘스트를 환영합니다.** PR 하나에 수정 또는 기능 하나만 포함하고 빌드와 테스트(`cargo test --workspace`)를 통과시켜 주세요. 여러 변경이 섞인 큰 PR은 검토하기 어려워 닫힐 수 있습니다.
- **번역**은 코드의 `common/`에 있는 `t!` / `tf!` 매크로로 관리합니다. 새 언어를 추가하려면 해당 매크로와 모든 문자열에 언어를 추가해야 합니다.

---

## 개발자 안내

### 디렉터리 구성
```
src/            설치 프로그램 (plugin-launcher.exe)
  main.rs         플러그인 표 PLUGINS: 이름, 문구, 설치/제거 함수, 아이콘
  install/        각 플러그인이 변경하는 항목과 복구 방법 (플러그인별 파일)
  cli.rs, ui.rs   같은 설치 함수를 호출하는 명령줄과 창 UI
common/         winrust-common: 언어 전환(t!/tf!: 12개 언어), UI 스타일/팔레트, reg.exe 출력 파서, NTFS MFT 리더
plugins/        각 플러그인의 소스, 플러그인마다 별도 크레이트
ReShell/        reshell (바탕 화면 단축키, topbar 안전장치), topbar와 함께 제공
payload.txt     설치 프로그램에 포함할 실행 파일 및 빌드 결과 경로
payload/        빌드한 실행 파일 (Git에는 포함되지 않음)
scripts/        빌드, 업데이트, 릴리스 스크립트
```
하나의 Cargo 워크스페이스입니다 (`Cargo.lock` 하나, 모든 exe는 `target\release`에 생성). `plugins/rust-search`와 `plugins/chrome-rs`는 `panic = "unwind"`가 필요해 별도로 빌드합니다 (`Cargo.toml` 참고).

### 언어 추가
`t!("русский", "english", ja: "日本語", pt: "português", zh: "中文", ko: "한국어")`와 `tf!(…)`는 현재 언어에 맞는 문구를 반환합니다. 러시아어와 영어는 필수이고 나머지는 선택 사항이며(`ja:`, `pt:`, `zh:`, `cs:`, `es:`, `de:`, `fr:`, `tr:`, `tw:`, `ko:`), 없으면 영어 문구를 표시합니다. 언어 목록은 `common/src/lib.rs`의 `Lang` enum에 있습니다.

### 빌드
Windows x64와 MSVC 도구체인이 포함된 Rust stable(1.88 이상)이 필요합니다.
```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```
결과: 플러그인이 모두 포함된 `target\release\plugin-launcher.exe`입니다. 빌드 전에 실행 중인 설치 프로그램을 닫으세요. 테스트: `cargo test --workspace` 및 `plugins\rust-search`에서 `cargo test`를 실행합니다. CI도 push마다 같은 작업을 실행합니다 (`.github/workflows/build.yml`).

| 스크립트 | 기능 |
|---|---|
| `build-all.ps1` | 전체 빌드: 플러그인 → `payload\` → 설치 프로그램 |
| `build-plugins.ps1` | 플러그인만 빌드해 `payload\`에 복사 (설치 프로그램은 다시 빌드하지 않음) |
| `update-plugin.ps1 <plugin>` | 설치 프로그램을 다시 빌드하지 않고 설치된 플러그인 하나를 빌드/재설치 (UAC 관리자 권한 요청) |
| `user-mode.ps1`, `dev-update.ps1` | 개발자 모드: Explorer 위에서 `%LOCALAPPDATA%`의 topbar, rust-explorer, rs-shell, reshell 실행 및 관리자 권한 없이 교체 |
| `check.ps1` | 세 프로젝트의 clippy와 테스트. 코딩 에이전트용 안내는 [AGENTS.md](AGENTS.md) |
| `bench.ps1` | 검색 및 작업 관리자 벤치마크 |
| `publish.ps1`, `release.ps1` | 변경사항 커밋 및 push, `WinRust.exe`가 포함된 GitHub 릴리스 생성 |

### 명령줄
**관리자 권한** 터미널에서 실행합니다.
```
plugin-launcher list
plugin-launcher install <plugin>... --yes (플러그인 이름 하나 이상 또는 기본 구성 요소 전체를 뜻하는 `all`; --yes가 없으면 경고만 표시)
plugin-launcher update <plugin>|all        (exe 옆의 payload\에서 재설치)
plugin-launcher uninstall <plugin>
plugin-launcher rollback --yes           (모두 제거)
plugin-launcher try [minutes]            (임시 폴더에서 15분간 작업 표시줄 체험 후 원래 상태로 복귀)
plugin-launcher autoupdate               (WinRust-update 작업이 실행하는 업데이트 확인을 즉시 수행)
```

새로 전체 설치할 때 `rust-explorer`를 포함하려면 `plugin-launcher install all rust-explorer --yes`를 실행합니다. `topbar`가 이미 설치되어 있다면 `rust-explorer`만 따로 설치할 수 있습니다.

한 명령에서 여러 플러그인을 지정하면 표의 순서대로 설치됩니다(`topbar`가 `rust-explorer`보다 먼저 설치됨). 하나가 실패해도 나머지는 계속 설치합니다. 종료 코드: 0 성공, 1 오류(하나 이상의 플러그인 실패), 2 잘못된 인수 또는 `--yes` 누락. 인수 없이 실행하면 창이 열립니다. 설치 로그: `%ProgramData%\plugin-launcher\install.log`.

### Windows 바탕 화면 호환성

Windows 탐색기의 바탕 화면을 필요로 하는 배경 화면 엔진 및 바탕 화면 정리 도구를 위해 오버레이는 선택형 [네이티브 바탕 화면 모드](docs/native-desktop.md)를 지원합니다.
WinRust 작업 표시줄과 도구는 유지하면서 Windows가 바탕 화면 아이콘과 메뉴를 관리합니다.

### 플러그인 추가
1. `plugins/<name>`에 크레이트를 만들고 루트 `Cargo.toml`의 `members`에 추가합니다.
2. `payload.txt`에 항목을 추가합니다.
3. `src/install/<name>.rs`에 설치/제거 함수를 작성하고 `src/install/mod.rs`에 `mod` 선언을 추가합니다. 값을 변경하기 전에 원래 값을 저장해야 제거 시 복원할 수 있습니다.
4. `PLUGINS`(`src/main.rs`)에 항목을 추가합니다. 창 크기와 명령줄은 자동으로 반영됩니다.

## 라이선스

원하는 라이선스를 선택해 [MIT](LICENSE-MIT) 또는 [Apache-2.0](LICENSE-APACHE)으로 사용할 수 있습니다.

---

<p align="center">
  <img src="assets/logo.svg" alt="" width="42"><br>
  <sub>Rust로 제작 · <a href="https://discord.gg/5H4r7kBsxP">Discord</a> · <a href="https://github.com/Lemxy/WinRust/issues/new">버그 제보</a> · WinRust가 도움이 되었다면 Star를 눌러 주세요</sub>
</p>
