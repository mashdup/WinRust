<p align="center"><img src="assets/logo.svg" alt="WinRust" width="160"></p>

<h1 align="center">WinRust</h1>

**Um shell do Windows escrito em Rust: mais rápido e mais leve que o original.** Programas nativos pequenos (sem .NET, sem Electron) que substituem partes do Windows: a barra de tarefas, o Explorador de Arquivos, a pesquisa de arquivos, o Gerenciador de Tarefas, além de um limpador de disco, um mapa de disco e um visualizador de fotos. Um instalador coloca tudo, um botão tira tudo.

[English](README.md) | [Русский](README.ru.md) | [日本語](README.ja.md) | Português (Brasil) | [简体中文](README.zh.md) | [한국어](README.ko.md)

<p align="center">
  <a href="https://github.com/Lemxy/WinRust/releases/latest"><img src="https://img.shields.io/github/v/release/Lemxy/WinRust?style=for-the-badge&logo=github&label=release&color=B7410E" alt="Latest release"></a>
  <a href="https://github.com/Lemxy/WinRust/releases"><img src="https://img.shields.io/github/downloads/Lemxy/WinRust/total?style=for-the-badge&label=downloads&color=0078D4" alt="Downloads"></a>
  <a href="https://github.com/Lemxy/WinRust/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/Lemxy/WinRust/build.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=build" alt="Build"></a>
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-join-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord"></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D4?style=flat-square" alt="Windows 10 | 11 x64">
  <img src="https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/no-.NET%20%C2%B7%20Electron-6E5494?style=flat-square" alt="No .NET, no Electron">
  <img src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-555?style=flat-square" alt="License">
  <a href="https://github.com/Lemxy/WinRust/stargazers"><img src="https://img.shields.io/github/stars/Lemxy/WinRust?style=flat-square&logo=github&color=E3B341" alt="Stars"></a>
</p>

<p align="center">
  <a href="https://github.com/Lemxy/WinRust/releases/latest"><b>⬇ Baixar WinRust.exe</b></a> ·
  <a href="#instalação">Instalação</a> ·
  <a href="#o-que-é-instalado">O que vem dentro</a> ·
  <a href="#comunidade">Comunidade</a> ·
  <a href="https://discord.gg/5H4r7kBsxP">Discord</a>
</p>

<p align="center"><img src="assets/th.jpg" alt="WinRust" width="480"></p>

> [!WARNING]
> **Leia isto primeiro.** O WinRust desativa a Pesquisa do Windows, oculta a barra de tarefas e pode desativar o Explorer como shell. O exe não tem assinatura de código, então o SmartScreen vai avisar. O instalador tenta criar antes um ponto de restauração (o Windows só o cria com a Proteção do Sistema ativada, no máximo um a cada 24 horas), então teste primeiro em uma máquina reserva ou em uma VM.
>
> **Baixe somente pelo [GitHub Releases](https://github.com/Lemxy/WinRust/releases).** O WinRust não tem site: `winrust.com` não é nosso.

## Instalação

1. Baixe o `WinRust.exe` da [última versão](https://github.com/Lemxy/WinRust/releases/latest) (Windows 10/11, x64).
2. Execute-o como administrador.
3. Escolha **Recomendada** e clique em **Instalar**: análise de disco, visualizador de fotos e Configurações; nada no Windows é substituído ou removido. Ou escolha **Escolher você mesmo** para o resto. A lista tem quatro seções: **Shell** (a barra de tarefas e a substituição do Explorer), **Substitutos de programas do Windows** (pesquisa, Gerenciador de Tarefas, Bloco de Notas, Calculadora e mais), **Apps que não mudam nada no Windows** e **Limpeza do Windows**. Ela começa como o sistema está: marque o que quiser e desmarque um componente instalado para removê-lo. Eles são instalados na ordem certa; um que falhe ou seja ignorado não impede os outros, e a última página mostra o resultado de cada um.

**Teste antes:** sem nada instalado, a primeira página tem **Testar por 15 minutos sem instalar**: a barra, o Iniciar e as configurações rápidas rodam de uma pasta temporária, depois fecham e a barra de tarefas do Windows volta. Nada é instalado.

A Pesquisa do Windows é opcional: em um Windows enxugado (por exemplo, uma imagem LTSC sem o serviço Pesquisa do Windows) essa etapa é ignorada com um aviso, em vez de falhar a instalação.

Se o UAC pedir a senha de **outro administrador**, as configurações por usuário (itens de inicialização, tarefas agendadas, perfil do PowerShell, permissões de pesquisa) ainda vão para o usuário que está conectado, não para o administrador que você digitou. Se o instalador não conseguir identificar quem é, ele para antes de alterar qualquer coisa.

**Atualizações automáticas:** após a primeira instalação, uma tarefa agendada `WinRust-update` (executa como SYSTEM, sem pedido do UAC) verifica a última versão na inicialização e uma vez por dia. Ela baixa o novo `WinRust.exe` (e qualquer programa que a versão traga separado) e confere cada arquivo com um manifesto assinado com a chave do projeto (uma versão adulterada ou sem assinatura é recusada); depois o novo `WinRust.exe` substitui os programas instalados que diferem dos que ele traz embutidos. Só arquivos que já estão instalados são substituídos. Um programa em execução passa para a nova versão na próxima vez que iniciar (logon ou reinicialização). Log: `%ProgramData%\plugin-launcher\install.log` (linhas `autoupdate:`). Para desativar, desative a tarefa `WinRust-update` no Agendador de Tarefas; **Remover tudo** a exclui.

**Atualização manual:** baixe o novo `WinRust.exe` na página de versões, execute-o como administrador e selecione os componentes que quer atualizar ou instalar. Um `rust-explorer` existente continua selecionado por padrão nas atualizações. Suas configurações e os valores originais do Windows salvos permanecem.

O instalador abre em inglês. A lista de idiomas fica no canto dele — English, Русский, 日本語, Português (Brasil), 简体中文, Čeština, Español, Deutsch, Français, Türkçe, 繁體中文, 한국어 (textos sem tradução aparecem em inglês) —, na engrenagem da barra (**Configurações da barra → Idioma**) e na página Personalização do rust-settings (**Idioma da interface**). A escolha fica em `%ProgramData%\WinRust\lang.txt` (`en`, `ru`, `ja`, `pt`, `zh`, `cs`, `es`, `de`, `fr`, `tr`, `zh-TW`, `ko`); todos os programas da WinRust em execução trocam em até um segundo, sem reiniciar (uma janela que monta alguns textos ao abrir, como menus ou cabeçalhos de coluna, os mostra no novo idioma na próxima vez que abrir).

## Avisos de antivírus

Alguns antivírus (Kaspersky, ESET, alguns mecanismos do VirusTotal) marcam o `WinRust.exe` ou excluem um dos programas que ele descompacta. São suposições heurísticas, não a assinatura de um malware conhecido. O WinRust parece suspeito para eles porque:

- o exe ainda não tem assinatura de código;
- ele leva seus programas dentro de um único arquivo e os descompacta durante a instalação;
- ele faz o que um substituto do shell precisa fazer: inicia seus programas no logon por tarefas agendadas, escuta atalhos da tecla Win, para o Explorer e a Pesquisa do Windows.

Para conferir o que você baixou:

- `Get-FileHash WinRust.exe` deve bater com o hash no `manifest.txt` da mesma versão (assinado com a chave do projeto; o atualizador automático confere o mesmo arquivo);
- todo o código-fonte está neste repositório, e a CI compila e testa cada push.

Se o instalador disser que um arquivo foi removido, foi o antivírus: restaure-o da quarentena e, por favor, informe o falso positivo ao fabricante (a maioria tem um formulário na web para isso).

## Remoção

- **Remover tudo** na janela do instalador desfaz tudo: a Pesquisa do Windows, a barra de tarefas, o Explorer e os serviços voltam.
- Sem o instalador (por exemplo, se o antivírus o apagou): **Configurações → Aplicativos → Aplicativos instalados → WinRust → Desinstalar** faz o mesmo que Remover WinRust.
- Um plugin por vez: `plugin-launcher uninstall <plugin>` (veja [Linha de comando](#linha-de-comando)).
- **Se a tela ficar sem barra de tarefas ou área de trabalho:** pressione Ctrl+Alt+Del → Gerenciador de Tarefas → Executar nova tarefa → `explorer.exe`, depois execute o instalador e clique em Remover tudo.

Na desinstalação, o `rust-explorer` restaura os valores de inicialização dos serviços e o limite de agrupamento do svchost salvos antes da instalação. Instalações antigas sem esses backups mantêm os valores atuais e informam um aviso.

## O que é instalado

| Plugin | O que você ganha | O que muda no Windows |
|---|---|---|
| **rust-search** | Pesquisa de arquivos em todas as unidades NTFS, Alt+Espaço. Com a topbar, Win+R abre o modo Executar dele: histórico, preenchimento de pastas (Tab), Ctrl+Shift+Enter executa como administrador. Win+S e Win+Q também abrem a pesquisa. Linhas instantâneas acima dos arquivos: uma calculadora (`2+2*2`, Enter copia), ferramentas e configurações do Windows pelo nome, `kill <nome>` encerra um programa, os comandos dos seus mods. A **loja de mods** fica fixada no topo do Iniciar (ou digite `mods`): mods da comunidade na linguagem de mods da WinRust (atalhos, comandos de pesquisa, temporizadores, reações a janelas / bateria / área de transferência, widgets na barra, expansões de texto; em sandbox, com as permissões mostradas antes de instalar), marcados **✓ Verificado por moderador** quando revisados e assinados ([crie o seu](mods/README.md)). Busca no texto dos arquivos: `text:phrase *.rs C:\folder` (extensões e pasta são opcionais; padrão: seu perfil de usuário). Lê texto puro, PDF e documentos do Office, começando pelos arquivos alterados recentemente. Não há indexação em segundo plano: a primeira busca lê os arquivos e pode levar minutos (o antivírus verifica cada um ao ser aberto); as seguintes levam segundos. O que foi aprendido fica em `%LOCALAPPDATA%\rs-search\content.bin` (centenas de MB para centenas de milhares de arquivos). | Desativa o serviço Pesquisa do Windows, bloqueia o SearchHost.exe, oculta a caixa de pesquisa da barra de tarefas |
| **rtaskmgr-win32** | Gerenciador de Tarefas (Ctrl+Shift+Esc o abre) | O `taskmgr.exe` é redirecionado para ele (o arquivo do sistema não é tocado). Também instala o limpador de disco **rs-du**. A página **Velocidade** tem interruptores opcionais e reversíveis: perfis Jogo / Trabalho (param serviços em segundo plano, fecham lançadores ou apps de sincronização e os iniciam de novo; com Jogo ativo, programas em segundo plano que ocupam um núcleo entram no modo de eficiência), limpar o cache de espera da memória (agora, ou automaticamente enquanto a topbar roda), bloquear os processos do menu Iniciar, widgets e Phone Link do Windows, um `winget upgrade` semanal no lugar de atualizadores de terceiros, exclusões do Defender para caches de compilação e bibliotecas de jogos, NTFS mais rápido (sem horário do último acesso, sem nomes 8.3), um arquivo hosts que bloqueia anúncios, menos trabalho em segundo plano (apps da Store fora do segundo plano, sem compartilhar atualizações entre PCs, sem atraso na inicialização) e desligar a segurança baseada em virtualização / integridade de memória (jogos mais rápidos, kernel menos protegido; pergunta antes). **Inicialização** também lista tarefas de logon/boot e serviços de início automático de terceiros, com o quanto cada um atrasou as últimas inicializações (o log de boot do próprio Windows). **O que está lento** mostra o tempo de drivers (DPC/interrupções), janelas travadas, disco lento e tempos de boot. Desinstalar reverte tudo |
| **topbar** | Uma barra no estilo do Windows 11: janelas, relógio, volume, menus Notificações pop-up sem o Explorer; Pesquisa, Visão de Tarefas e a engrenagem podem ser ocultadas; campo de pesquisa largo, tamanho do texto e botão de teclado virtual. Novas opções: ícones centralizados; cada barra só com as janelas do seu monitor; miniaturas ao clicar em várias janelas; PrtSc captura uma região; sem seleção ao passar o mouse no Alt+Tab e sem o banner da loja. Clicar numa notificação mostra o texto completo, e a lista de redes tem um botão VPN. | Oculta a barra de tarefas original. Também instala o **reshell** (atalhos: Win+Ctrl+1/2/3 e Win+\` alternam áreas de trabalho (Win+1..9 abrem os botões de apps da barra), Win+D mostra a área de trabalho, Win+I abre as Configurações, Win+E o gerenciador de arquivos; traz a barra de tarefas de volta se a barra morrer), o **rs-du** e um bloco no seu perfil do PowerShell (`zoxide`, `grep`=rg, `ll`=eza, `cat`=bat; não faz nada se faltarem). A engrenagem (ou **Configurações da barra** no menu do botão direito da barra) abre uma janela de configurações com seções à esquerda: Tema e cores (o estilo, qualquer cor da barra e das janelas da WinRust, a opacidade da barra), Aparências salvas (salve suas próprias aparências e alterne entre elas), Posição e tamanho (borda inferior / superior / esquerda / direita, ocultar automaticamente, tamanho da barra, dos ícones e do texto), Botões na barra (no centro ou na ponta esquerda como no Windows 10, Iniciar no canto esquerdo, quais botões aparecem), Janelas e notificações (encaixe, lado a lado, uma barra em cada monitor, Alt+Tab), Idioma e Restaurar; as mudanças valem na hora e o teclado também funciona (setas, Enter, Tab, Esc). Os botões de apps são reordenados arrastando Além disso: o Iniciar agrupa os apps pelas pastas do menu Iniciar (os fixados ficam no topo, os demais continuam na lista); com o campo de pesquisa largo, você digita direto nele e os resultados abrem acima; widgets de CPU e memória embutidos; a barra de cada monitor extra pode mostrar seus próprios ícones da bandeja; um clique do meio enquanto arrasta uma janela a leva para o próximo monitor. |
| **rust-explorer** | Um gerenciador de arquivos com abas, e a área de trabalho Lixeira, WSL e OneDrive no painel esquerdo; Abrir no Terminal / VS Code; opcionalmente todas as pastas em uma janela; arquivos são copiados de e para celulares. | Pastas e unidades abrem nele; **o Explorer deixa de ser o shell** (volta sozinho se a topbar falhar). Em instalações novas, ajusta as configurações de inicialização de InventorySvc e DoSvc, e o limite de agrupamento do svchost, quando os valores podem ser salvos em backup. Copiador próprio (vários arquivos ao mesmo tempo em SSDs, sem buffer para arquivos grandes, progresso na linha de status) e, no botão direito, **Compactar em ZIP** (todos os núcleos) / **Extrair aqui** (ZIP e 7z), com nosso próprio motor de ZIP; um `.zip` abre como uma pasta (navegar, copiar para fora, abrir arquivos dele). "Mostrar na pasta" a partir de outros programas seleciona o arquivo (para as pastas comuns: Downloads, Documentos, Área de Trabalho, Imagens, Músicas, Vídeos e as fixadas, também quando nenhuma janela está aberta); os botões voltar / avançar do mouse funcionam; clique com o botão direito na área de trabalho para ocultar ou redimensionar os ícones e o texto, ou para Configurações de exibição e Personalizar; os menus da área de trabalho e das pastas também abrem o cmd ou o PowerShell como administrador naquela pasta; celulares e câmeras aparecem em Portable devices (navegar, abrir arquivos). Requer a topbar |
| **rust-explorer-app** | Só o gerenciador de arquivos rust-explorer, ao lado da barra de tarefas normal do Windows ("WinRust Explorer" no Iniciar); o topbar não é necessário. Em **Escolher você mesmo**, na seção Apps que não mudam nada no Windows | Nada, além do arquivo e de um atalho |
| **wiztree** | Um mapa de uso de disco ("WinRust Disk" no Iniciar) | Nada, além do arquivo e de um atalho |
| **photoview** | Um visualizador de fotos rápido | Adiciona-o a "Abrir com" (ele não vira o padrão) |
| **wintools** | Bloco de Notas, Calculadora, Editor do Registro, Visualizador de Eventos, Gerenciador de Dispositivos, Gerenciamento de Disco, player e avisos próprios. Só formata, redimensiona e exclui volumes que não são do sistema; só mostra os próprios avisos | Seguem o estilo WinRust escolhido. Substitui Bloco de Notas, Calculadora, regedit, Visualizador de Eventos, Gerenciador de Dispositivos, Gerenciamento de Disco e Windows Media Player via IFEO; desinstalar restaura |
| **rust-settings** | Configurações em Rust: tela (resolução, taxa de atualização), som (volume), plano de energia e espaço nas unidades, volume por app e escolha de dispositivo, luz noturna, disposição das telas por arrastar, adaptadores de rede, Wi-Fi em qualquer adaptador (senha ou 802.1X), VPN e proxy, hotspot móvel (nome, senha), Bluetooth, apps, Windows Update, limpeza de disco, tema, sobre A página **Menu do botão direito** desliga o que os programas adicionam a esse menu (reversível, vale após reiniciar o gerenciador de arquivos). Transferência de arquivos por Bluetooth, dados recebidos e enviados por adaptador e programas com tamanho e data de instalação. A página **Segurança** mostra o estado do antivírus e do firewall, faz verificação rápida, completa ou de uma pasta, atualiza as definições e lista as detecções recentes e o estado do SmartScreen, da integridade da memória, da Inicialização segura e do TPM; desativar a proteção abre a janela do próprio Windows. | Nada, além do arquivo e de um atalho. Win+I e os menus da barra abrem esta janela no lugar das Configurações do Windows (só algumas páginas raras ainda abrem as do sistema) |
| **debloat** | Desativa: telemetria, diagnósticos, Copilot, Recall, anúncios no Iniciar, Edge em segundo plano | Serviços e políticas de registro; os valores antigos são salvos e restaurados na desinstalação. **Somente linha de comando:** `install debloat --yes` |
| **purge** | Remove o lixo pré-instalado como o Tiny11 faz: Clipchamp, Notícias, Clima, sobreposições do Xbox, Teams, Cortana, Widgets, Skype e mais, além de tarefas de telemetria | **IRREVERSÍVEL, sem desfazer.** Os apps são removidos para todos os usuários e da imagem; a Store, as Configurações, o Iniciar e os runtimes ficam. Execute o `purge.exe` primeiro: ele só lista. **Somente linha de comando:** `install purge --yes` (OneDrive e Edge: `purge.exe --apply --onedrive --edge`) |

Toda alteração é reversível: desinstalar devolve os valores que existiam antes.

## Estilos

A engrenagem na ponta esquerda da barra abre as **Configurações da barra**; um estilo escolhido na página **Tema** vale na hora para a barra, o gerenciador de arquivos (rust-explorer) e a janela de pesquisa (Alt+Espaço):

| Estilo | Aparência |
|---|---|
| **Normal** | Azul do Windows 11, a barra embaixo |
| **Terminal** | Verde sobre preto, Consolas, cantos retos |
| **Dock flutuante** | Uma barra em forma de pílula no meio; janelas maximizadas ganham a tela toda, o dock se afasta por cima delas e volta na borda inferior |
| **Tiling** | Uma barra fina no topo, destaque âmbar, arredondada como a Normal; "Lado a lado" coloca as janelas abertas lado a lado |
| **Estrada branca** | Marfim claro com dourado: triângulos low-poly suaves, alguns contornados em dourado, atrás da barra, de seus painéis e do rust-settings |
| **Rubi** | Granada profunda com destaque rubi brilhante: um degradê suave de cima para baixo com um leve brilho, atrás da barra e de seus painéis |
| **Windows 98** (BETA) | Cinza clássico com destaque azul-marinho, cantos retos, Tahoma. Por enquanto só cores, cantos e fonte: ainda sem bordas 3D |
| **Windows 7** (BETA) | Azul vítreo no estilo Aero, texto branco |

A janela de configurações também define a posição da barra (embaixo, à esquerda ou à direita: uma barra lateral mostra só ícones e os painéis abrem ao lado dela) e o ocultar automático.

A escolha fica em `%ProgramData%\WinRust\style.txt`.

Para um dock flutuante verde-azulado, acrescente as duas linhas de [Mist Teal](assets/themes/mist-teal.txt) em `%ProgramData%\WinRust\themes.txt` (UTF-8) e abra **Configurações da barra → Visuais salvos**.

Para o visual acompanhar o Windows: **Configurações da barra → Visuais salvos → Seguir o Windows**, escolha um visual salvo para o modo claro e o escuro.

Fundo translúcido nas prévias do Alt+Tab e da barra: **Configurações da barra → Fundo transparente nas prévias**.

## Benchmark

Medições pontuais em uma única máquina (Windows 11 IoT Enterprise 10.0.26300, RTX 4060 Laptop, NTFS). Trate-as como ordens de grandeza, não como números de laboratório.

| O quê | Windows | WinRust | Diferença |
|---|---|---|---|
| Pesquisa de arquivos (rust-search em todo o C: vs `dir /s` em uma pasta) | 8.340 ms | 45 ms | **185×** · 99,5% mais rápido |
| Igual, contra `Get-ChildItem -Recurse` | 16.200 – 28.600 ms | 45 ms | **360–636×** · 99,7–99,8% mais rápido |
| Abrir uma janela de pasta (rust-explorer, mediana de 5 execuções) | 420 ms | 60 ms | **7×** · 86% mais rápido |
| Memória do shell (topbar + rust-explorer + rs-shell + reshell vs explorer.exe) | 366 MB | 46 MB | **8×** · 87% menos |
| Igual, mais o índice de pesquisa (53 MB) | 366 MB | 99 MB | **3,7×** · 73% menos |
| Tamanho do binário do gerenciador de arquivos (agora com ZIP e 7z dentro) | 3.280 KB | 1.284 KB | **2,6×** · 61% menor |
| Tamanho do binário do gerenciador de tarefas | 5.791 KB | 1.186 KB | **4,9×** · 80% menor |
| CPU ociosa da barra (topbar após otimização, % de um núcleo) | 0,00–0,10% (explorer) | 0,05–0,10% | no mesmo nível do Explorer |
| Copiar 5.000 arquivos pequenos, ~160 MB (rust-explorer: IFileOperation, o motor do Explorer, vs copiador próprio) | 16,3 s | 2,3 s | **7×** · 86% mais rápido |
| Copiar um arquivo de 1 GB (idem) | 0,58 s | 0,60 s | igual |
| Compactar os mesmos 5.000 arquivos em ZIP (`Compress-Archive` vs Compactar em ZIP do rust-explorer) | 48,4 s | 0,75 s | **64×** · 98% mais rápido |

Resumindo: **61–99% mais rápido ou menor nos testes de tamanho/velocidade, igual na CPU ociosa e na cópia de um arquivo grande.** Ressalvas: o rs pesquisa um índice MFT pronto (e paga 53 MB de memória por isso), enquanto `dir` e PowerShell percorrem o disco do zero; o explorer.exe continuava rodando com suas janelas durante o teste, então o ganho de memória está um pouco exagerado; a Pesquisa do Windows e o Gerenciador de Tarefas original não foram comparados. As execuções de cópia e ZIP (`cargo test -p rust-explorer --release bench -- --ignored`) foram únicas, com dados recém-gravados, então os dois lados leram do cache de memória; nosso ZIP saiu um pouco maior (0,9 MB contra 0,7 MB) porque cada arquivo é compactado em seu próprio núcleo.

### Carga em segundo plano

Os programas que ficam rodando, antes e depois da reescrita orientada a eventos da v0.5.7, na mesma máquina: tempo de CPU em 60 s de área de trabalho ociosa (`TotalProcessorTime` do processo), memória privada e handles abertos. "Antes" é a build instalada logo antes da reescrita.

| Programa | CPU ociosa antes | depois | Memória privada antes | depois | Handles antes | depois |
|---|---|---|---|---|---|---|
| topbar | 6,3 ms/s (0,63% de um núcleo) | 0,5 ms/s (0,05%) | 9,2 MB | 7,7 MB | 459 | 426 |
| rs-launcher (Alt+Espaço, oculto) | 6,3 ms/s (0,63%) | 0 | 12,7 MB | 1,4 MB | 800 | 110 |
| rs-shell | 2,1 ms/s (0,21%) | 0 | 1,2 MB | 1,3 MB | 95 | 102 |
| rs (serviço do índice de pesquisa) | 0 | 0,26 ms/s | 59,6 MB | 56,7 MB | 70 | 70 |

O que mudou: a barra segue os eventos das janelas em vez de listar todas as janelas duas vezes por segundo, e desenha o fundo uma vez em vez de a cada quadro; o rs-launcher não atualiza mais a lista inteira de processos a cada 2 s; o rs-shell parou de iniciar o reg.exe e de tirar instantâneos dos processos. A linha de CPU ociosa da tabela acima foi medida de outro jeito, antes deste trabalho.

## Capturas de tela

**Barra de tarefas**

![Barra de tarefas na área de trabalho](docs/screenshots/taskbar.webp)

**Gerenciador de Tarefas** (interface em russo)

![Gerenciador de Tarefas](docs/screenshots/task-manager.webp)

**Gerenciador de arquivos**

![Gerenciador de arquivos](docs/screenshots/explorer.webp)

---

## Comunidade

<p align="center">
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-WinRust%20community-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" height="42"></a>
</p>
<p align="center">Dúvidas, ajuda, ideias e o seu setup: converse com outros usuários e com o desenvolvedor, em inglês e russo.</p>

## Para desenvolvedores

### Estrutura
```
src/            o instalador (plugin-launcher.exe)
  main.rs         a tabela de plugins PLUGINS: nome, textos, par instalar/desinstalar, ícone
  install/        o que cada plugin altera e como é desfeito (um arquivo por plugin)
  cli.rs, ui.rs   a linha de comando e a janela; ambos chamam as mesmas funções de instalação
common/         winrust-common: troca de idioma (t!/tf!: 12 idiomas), estilos e paletas da interface, analisador da saída do reg.exe, leitor da MFT do NTFS
plugins/        fontes de cada plugin, cada um em seu próprio crate
ReShell/        reshell (atalhos da área de trabalho, rede de segurança da topbar), vem com a topbar
payload.txt     os exes embutidos no instalador e onde a compilação os coloca
payload/        esses exes depois de compilados (não estão no git)
scripts/        compilação, atualização, versão
```
Tudo é um único workspace do cargo (um `Cargo.lock`, todos os exes em `target\release`). `plugins/rust-search` e `plugins/chrome-rs` são compilados separadamente porque precisam de `panic = "unwind"` (veja `Cargo.toml`).

### Adicionar um idioma
`t!("русский", "english", ja: "日本語", pt: "português", zh: "中文", ko: "한국어")` e `tf!(…)` devolvem cada texto no idioma atual. Russo e inglês são obrigatórios; os outros são opcionais (`ja:`, `pt:`, `zh:`, `cs:`, `es:`, `de:`, `fr:`, `tr:`, `tw:`, `ko:`) e, sem eles, aparece o inglês. Os idiomas são o `Lang` em `common/src/lib.rs`.

### Compilação
Requer Windows x64, Rust stable (1.88+) com a toolchain MSVC.
```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```
Resultado: `target\release\plugin-launcher.exe`, com todos os plugins dentro. Feche antes um instalador em execução. Testes: `cargo test --workspace` (e `cargo test` em `plugins\rust-search`). O CI roda o mesmo a cada push (`.github/workflows/build.yml`).

| Script | O que faz |
|---|---|
| `build-all.ps1` | tudo: plugins → `payload\` → instalador |
| `build-plugins.ps1` | só os plugins → `payload\` (sem recompilar o instalador) |
| `update-plugin.ps1 <plugin>` | recompila e reinstala um plugin instalado sem recompilar o instalador (pede administrador pelo UAC) |
| `user-mode.ps1`, `dev-update.ps1` | modo desenvolvedor: roda topbar, rust-explorer, rs-shell e reshell a partir de `%LOCALAPPDATA%` sobre o Explorer e os troca sem administrador |
| `check.ps1` | clippy e testes dos três projetos; notas para agentes de programação em [AGENTS.md](AGENTS.md) |
| `bench.ps1` | o benchmark da pesquisa e do Gerenciador de Tarefas |
| `publish.ps1`, `release.ps1` | commit e push; versão no GitHub com o `WinRust.exe` |

### Linha de comando
De um terminal **com direitos de administrador**:
```
plugin-launcher list
plugin-launcher install <plugin>... --yes (um ou mais nomes, ou `all` para os componentes padrão; sem --yes só mostra avisos)
plugin-launcher update <plugin>|all        (reinstala a partir de payload\ ao lado do exe)
plugin-launcher uninstall <plugin>
plugin-launcher rollback --yes           (remove tudo)
plugin-launcher try [minutos]            (a barra por 15 min a partir de uma pasta temporária, depois tudo como antes)
plugin-launcher autoupdate               (uma verificação de atualização agora: o que a tarefa WinRust-update executa)
```

Para ver o que a instalação faria sem mudar nada: `plugin-launcher install <plugin>...|all --dry-run --json`.

Para incluir o `rust-explorer` em uma instalação em massa nova, execute `plugin-launcher install all rust-explorer --yes`. Se a `topbar` já estiver instalada, você pode instalar o `rust-explorer` sozinho.
Vários plugins em um comando são instalados na ordem da tabela (topbar antes do rust-explorer); um que falhe não impede os demais. Códigos de saída: 0 sucesso, 1 erro (pelo menos um plugin falhou), 2 argumentos inválidos ou falta de `--yes`. Sem argumentos, a janela abre. Log de instalação: `%ProgramData%\plugin-launcher\install.log`.

### Adicionar um plugin
1. Um crate em `plugins/<nome>`, adicionado a `members` no `Cargo.toml` da raiz.
2. Uma linha em `payload.txt`.
3. `src/install/<nome>.rs` com um par instalar/desinstalar (e uma linha `mod` em `src/install/mod.rs`). Salve os valores originais antes de alterar qualquer coisa, para que a desinstalação possa devolvê-los.
4. Uma entrada em `PLUGINS` (`src/main.rs`). A janela, a altura dela e a linha de comando a reconhecem sozinhas.

## Licença

Licenciado sob [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE), à sua escolha.

---

<p align="center">
  <img src="assets/logo.svg" alt="" width="42"><br>
  <sub>Feito com Rust · <a href="https://discord.gg/5H4r7kBsxP">Discord</a> · <a href="https://github.com/Lemxy/WinRust/issues/new">Reportar um bug</a> · Deixe uma estrela se o WinRust te ajudou</sub>
</p>
