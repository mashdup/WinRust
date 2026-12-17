<p align="center"><img src="assets/logo.svg" alt="WinRust" width="140"></p>

<h1 align="center">WinRust</h1>

<p align="center"><b>Windows, sans le superflu.</b><br>La barre des tâches, l’Explorateur de fichiers, la recherche de fichiers et le Gestionnaire des tâches réécrits en Rust : natifs, compacts et rapides.</p>

<p align="center">
  <a href="https://github.com/Lemxy/WinRust/releases/latest"><img src="https://img.shields.io/github/v/release/Lemxy/WinRust?style=for-the-badge&logo=github&label=version&color=B7410E" alt="Dernière version"></a>
  <a href="https://github.com/Lemxy/WinRust/releases"><img src="https://img.shields.io/github/downloads/Lemxy/WinRust/total?style=for-the-badge&label=téléchargements&color=0078D4" alt="Téléchargements"></a>
  <a href="https://github.com/Lemxy/WinRust/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/Lemxy/WinRust/build.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=compilation" alt="Compilation"></a>
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-rejoindre-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord"></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D4?style=flat-square" alt="Windows 10 | 11 x64">
  <img src="https://img.shields.io/badge/made%20with-Rust-B7410E?style=flat-square&logo=rust&logoColor=white" alt="Réalisé avec Rust">
  <img src="https://img.shields.io/badge/no-.NET%20%C2%B7%20Electron-6E5494?style=flat-square" alt="Sans .NET ni Electron">
  <img src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-555?style=flat-square" alt="Licence">
  <a href="https://github.com/Lemxy/WinRust/stargazers"><img src="https://img.shields.io/github/stars/Lemxy/WinRust?style=flat-square&logo=github&color=E3B341" alt="Étoiles"></a>
</p>

<p align="center">
  <a href="https://github.com/Lemxy/WinRust/releases/latest"><b>⬇ Télécharger WinRust.exe</b></a> ·
  <a href="#installation">Installation</a> ·
  <a href="#composants-installés">Contenu</a> ·
  <a href="#communauté">Communauté</a> ·
  <a href="https://discord.gg/5H4r7kBsxP">Discord</a>
</p>

<p align="center"><a href="README.md">English</a> | <a href="README.ru.md">Русский</a> | <a href="README.ja.md">日本語</a> | <a href="README.pt-BR.md">Português (Brasil)</a> | <a href="README.zh.md">简体中文</a> | <a href="README.ko.md">한국어</a> | <b>Français</b></p>

![La barre WinRust et son menu des paramètres, thème Rubis](docs/screenshots/taskbar.webp)

> [!WARNING]
> **À lire avant toute chose.** WinRust désactive Windows Search, masque la barre des tâches et peut désactiver Explorer comme shell. L’exécutable n’est pas signé : SmartScreen affichera un avertissement. L’installateur tente d’abord de créer un point de restauration (uniquement si la protection du système est activée, au plus un par 24 heures) ; essayez d’abord le programme sur une machine de test ou virtuelle.
>
> **Téléchargez-le uniquement depuis [GitHub Releases](https://github.com/Lemxy/WinRust/releases).** WinRust n’a pas de site Web : `winrust.com` ne nous appartient pas.

## Pourquoi WinRust

<table>
<tr>
<td width="33%" valign="top">⚡ <b>Rapide</b><br>Une fenêtre de dossier s’ouvre en 60 ms au lieu de 420 ms ; une recherche sur tout le disque C: prend 45 ms (<a href="#banc-dessai">mesures</a>).</td>
<td width="33%" valign="top">🪶 <b>Léger</b><br>Le shell complet utilise 46 Mo de mémoire, contre 366 Mo pour explorer.exe.</td>
<td width="33%" valign="top">🦀 <b>Natif</b><br>De petits programmes Win32 : sans .NET ni Electron.</td>
</tr>
<tr>
<td width="33%" valign="top">↩️ <b>Réversible</b><br>Chaque valeur est sauvegardée avant modification et restaurée à la désinstallation. Un bouton suffit à tout supprimer.</td>
<td width="33%" valign="top">🎨 <b>À votre goût</b><br>Huit styles (Rubis, Terminal, Dock flottant, Windows 98 et plus), couleurs au choix, barre sur n’importe quel bord, 12 langues.</td>
<td width="33%" valign="top">💬 <b>Ensemble</b><br>Aide, idées et configurations en anglais et en russe sur <a href="https://discord.gg/5H4r7kBsxP">Discord</a>.</td>
</tr>
</table>

## Aperçu

| Exécuter (Win+R) | Gestionnaire de fichiers |
|---|---|
| ![Fenêtre Exécuter avec les commandes récentes](docs/screenshots/run.webp) | ![rust-explorer, thème Rubis](docs/screenshots/explorer.webp) |

**Gestionnaire des tâches** (interface en russe)

![Gestionnaire des tâches](docs/screenshots/task-manager.webp)

## Installation

1. Téléchargez `WinRust.exe` depuis la [dernière version](https://github.com/Lemxy/WinRust/releases/latest) (Windows 10/11, x64).
2. Exécutez-le en tant qu’administrateur.
3. Choisissez **Express (recommandé)**, puis cliquez sur **Install** : recherche, Gestionnaire des tâches, barre, Paramètres, analyse de disque et visionneuse de photos sont installés ; rien n’est supprimé et Explorer reste en place. Ou choisissez **Custom (advanced)** pour sélectionner les composants, dont `rust-explorer` (remplace le shell Windows Explorer ; l’option **Replace Explorer** est aussi derrière l’engrenage de la barre), et les extras. L’installation respecte l’ordre requis ; l’échec ou l’omission d’un composant n’empêche pas les autres, et la dernière page affiche le résultat de chacun.

**Essayer d’abord :** si rien n’est installé, la première page propose **Try for 15 minutes without installing** : la barre, Démarrer et les paramètres rapides s’exécutent depuis un dossier temporaire, puis se ferment et la barre Windows revient. Rien n’est installé.

**Mode sans risque** installe WinRust Settings, WinRust Disk et Photo Viewer sans modifier Windows Search, le Gestionnaire des tâches ni Explorer. Si ces trois outils sont installés, il ne les met à jour qu’eux. Les composants WinRust déjà installés, y compris les remplacements choisis précédemment, restent présents. Choisissez **Custom** pour retirer un remplacement existant.

Windows Search est facultatif : sur une version allégée de Windows (par exemple une image LTSC sans le service Windows Search), cette étape est ignorée avec un avertissement au lieu de faire échouer l’installation.

Si l’UAC demande le mot de passe **d’un autre administrateur**, les paramètres propres à l’utilisateur (éléments de démarrage, tâches planifiées, profil PowerShell, autorisations de recherche) restent associés à l’utilisateur connecté, et non à l’administrateur dont les identifiants sont saisis. Si l’installateur ne parvient pas à identifier cet utilisateur, il s’arrête avant toute modification.

**Mises à jour automatiques :** après la première installation, une tâche planifiée `WinRust-update` (exécutée en tant que SYSTEM, sans demande UAC) vérifie la dernière version au démarrage puis une fois par jour. Elle télécharge le nouveau `WinRust.exe` (et tout programme publié séparément avec une version), puis vérifie chaque fichier à l’aide du manifeste signé avec la clé du projet ; une version altérée ou non signée est refusée. Le nouveau `WinRust.exe` remplace ensuite les programmes installés qui diffèrent de ceux qu’il contient. Seuls les fichiers déjà installés sont remplacés. Un programme en cours d’exécution adopte la nouvelle version à son prochain démarrage (ouverture de session ou redémarrage). Journal : `%ProgramData%\plugin-launcher\install.log` (lignes `autoupdate:`). Pour désactiver cette fonction, désactivez la tâche `WinRust-update` dans le Planificateur de tâches ; **Remove WinRust** la supprime.

**Mise à jour manuelle :** téléchargez le nouveau `WinRust.exe` depuis la page des versions, exécutez-le en tant qu’administrateur et cliquez sur **Update** dans la carte Express (les composants installés sont réinstallés et ceux qui manquent sont ajoutés), ou choisissez Custom. Un `rust-explorer` déjà présent reste coché. Vos paramètres et les valeurs Windows d’origine sauvegardées sont conservés.

L’installateur est en anglais. Le menu déroulant de langue se trouve dans son coin : English, Русский, 日本語, Português (Brasil), 简体中文, Čeština, Español, Deutsch, Français, Türkçe, 繁體中文, 한국어 (un texte non traduit s’affiche en anglais). La même liste se trouve derrière l’engrenage de la barre (**Bar settings → Language**) et sur la page Personnalisation de rust-settings (**Interface language**). Le choix est enregistré dans `%ProgramData%\WinRust\lang.txt` (`en`, `ru`, `ja`, `pt`, `zh`, `cs`, `es`, `de`, `fr`, `tr`, `zh-TW`, `ko`) ; tous les programmes WinRust en cours adoptent la langue en moins d’une seconde, sans redémarrage. Les fenêtres qui construisent certains textes à leur ouverture (menus ou en-têtes de colonnes, par exemple) les affichent dans la nouvelle langue la prochaine fois qu’elles sont ouvertes.

## Alertes des antivirus

Certains antivirus (Kaspersky, ESET, quelques moteurs sur VirusTotal) signalent `WinRust.exe` ou suppriment l’un des programmes qu’il décompresse. Ce sont des suppositions heuristiques, pas la signature d’un logiciel malveillant connu. WinRust leur paraît suspect parce que :

- l’exe n’est pas encore signé ;
- il transporte ses programmes dans un seul fichier et les décompresse pendant l’installation ;
- il fait ce que doit faire un remplaçant du shell : il lance ses programmes à l’ouverture de session par des tâches planifiées, écoute les raccourcis de la touche Windows, arrête l’Explorateur et Windows Search.

Pour vérifier ce que vous avez téléchargé :

- `Get-FileHash WinRust.exe` doit correspondre au hachage du `manifest.txt` de la même version (signé avec la clé du projet ; la mise à jour automatique vérifie le même fichier) ;
- tout le code source est dans ce dépôt, et la CI compile et teste chaque push.

Si l’installateur indique qu’un fichier a été supprimé, c’est l’antivirus : restaurez-le depuis la quarantaine et signalez le faux positif à l’éditeur (la plupart ont un formulaire en ligne).

## Suppression

- **Remove WinRust** sur la première page de l’installateur annule toutes les modifications : Windows Search, la barre des tâches, Explorer et les services sont rétablis.
- Sans l’installateur (par exemple si l’antivirus l’a supprimé) : **Paramètres → Applications → Applications installées → WinRust → Désinstaller** produit le même résultat que Remove WinRust.
- Un module à la fois : `plugin-launcher uninstall <plugin>` (voir [Ligne de commande](#ligne-de-commande)).
- **Si l’écran n’affiche plus de barre des tâches ni de bureau :** appuyez sur Ctrl+Alt+Suppr → Gestionnaire des tâches → Exécuter une nouvelle tâche → `explorer.exe`, puis lancez l’installateur et cliquez sur Remove WinRust.

À la désinstallation, `rust-explorer` restaure les valeurs de démarrage des services et le seuil de regroupement svchost sauvegardés avant l’installation. Les services dont les paramètres de démarrage ont été modifiés retrouvent également l’état (en cours d’exécution ou arrêté) enregistré avant le changement. Les anciennes installations ne peuvent restaurer que les valeurs qu’elles avaient sauvegardées.

## Composants installés

| Module | Fonctionnalités | Modifications de Windows |
|---|---|---|

| **rust-search** | Recherche de fichiers sur tous les disques NTFS, Alt+Espace. Recherche dans le contenu des fichiers : `text:phrase *.rs C:\folder` (extensions et dossier facultatifs ; par défaut, votre profil utilisateur). Lit le texte brut, les PDF et les documents Office, en commençant par les fichiers récemment modifiés. Aucune indexation en arrière-plan : la première recherche lit les fichiers et peut prendre plusieurs minutes (l’antivirus analyse chacun à l’ouverture), les suivantes quelques secondes. Ce qui est mémorisé est dans `%LOCALAPPDATA%\rs-search\content.bin` (quelques centaines de Mo pour des centaines de milliers de fichiers). | Désactive le service Windows Search, bloque SearchHost.exe, masque le champ de recherche de la barre des tâches |
| **topbar** | Barre façon Windows 11 : fenêtres, horloge, volume, notifications contextuelles sans Explorer ; Recherche, Vue des tâches et engrenage masquables ; champ de recherche large, taille du texte, bouton de clavier tactile. Options : rangée d’applications centrée ; chaque barre n’affiche que les fenêtres de son écran ; aperçu de plusieurs fenêtres au clic ; capture de région avec PrtSc ; désactivation du survol Alt+Tab et de la bannière Store. Clic sur une notification pour en lire le texte complet ; bouton VPN dans la liste réseau. | Masque la barre Windows. Installe aussi **reshell** (raccourcis : Win+Ctrl+1/2/3 et Win+` changent de bureau virtuel (Win+1..9 ouvrent les boutons d’applications de la barre), Win+D affiche le bureau, Win+I ouvre Paramètres, Win+E le gestionnaire de fichiers ; restaure la barre Windows si topbar s’arrête), **rs-du**, et un bloc dans le profil PowerShell (`zoxide`, `grep`=rg, `ll`=eza, `cat`=bat ; sans effet si ces outils ne sont pas installés). L’engrenage (ou **Bar settings** dans le menu contextuel de la barre) ouvre les paramètres : Thème et couleurs (style, couleurs de la barre et des fenêtres WinRust, opacité), Apparences enregistrées, Position et taille (bas / haut / gauche / droite, masquage auto, tailles), Boutons de la barre (centrés ou alignés à gauche comme Windows 10, Démarrer à l’extrême gauche, boutons affichés), Fenêtres et notifications (ancrage, mosaïque, barre sur chaque écran, Alt+Tab), Langue et Réinitialiser ; application immédiate et navigation au clavier (flèches, Entrée, Tab, Échap). Réorganisation des boutons par glisser-déposer. Démarrer regroupe les applications selon leurs dossiers (épinglées en premier) ; avec la recherche large, saisie directe et résultats superposés ; widgets CPU/mémoire ; icônes de notification propres à chaque écran ; clic milieu pendant le déplacement d’une fenêtre pour l’envoyer à l’écran suivant. |
| **rust-explorer** | Gestionnaire de fichiers à onglets, Corbeille du bureau, WSL et OneDrive dans le volet gauche ; ouvrir dans Terminal / VS Code ; option pour ouvrir tous les dossiers dans une seule fenêtre ; copie de fichiers depuis et vers les téléphones. | Ouvre les dossiers et lecteurs ; **Explorer cesse d’être le shell** (revient automatiquement si topbar tombe en panne). Sur les nouvelles installations, ajuste les démarrages d’InventorySvc et DoSvc et le seuil de regroupement svchost lorsque leurs valeurs peuvent être sauvegardées. Copieur intégré (plusieurs fichiers à la fois sur SSD, sans tampon pour les gros fichiers, progression dans la barre d’état) ; menu contextuel **Compresser en ZIP** (tous les cœurs) / **Extraire ici** (ZIP et 7z), moteur ZIP intégré ; un `.zip` s’ouvre comme un dossier (navigation, copie, ouverture de fichiers). « Afficher dans le dossier » sélectionne le fichier (dossiers courants, y compris les éléments épinglés, même sans fenêtre ouverte) ; boutons Précédent/Suivant de la souris ; clic droit sur le bureau pour masquer ou redimensionner icônes et texte, ouvrir Affichage ou Personnalisation ; menus du bureau et des dossiers pour lancer cmd ou PowerShell comme administrateur dans ce dossier ; téléphones et appareils photo sous Appareils portables (navigation et ouverture). topbar requis. |
| **rust-explorer-app** | Gestionnaire rust-explorer seul, à côté de la barre Windows normale (« WinRust Explorer » dans Démarrer) ; topbar non requis. Dans Custom, sous Extras. | Aucun changement hormis le fichier et un raccourci. |
| **wiztree** | Carte d’occupation du disque (« WinRust Disk » dans Démarrer). | Aucun changement hormis le fichier et un raccourci. |
| **photoview** | Visionneuse photo rapide. | Ajouté à « Ouvrir avec » (ne devient pas l’application par défaut). |
| **wintools** | Bloc-notes, calculatrice, éditeur du Registre, Observateur d’événements, Gestionnaire de périphériques, Gestion des disques, lecteur multimédia et notifications propres. Gestion des disques ne formate, redimensionne, crée ou supprime que les volumes non système ; les notifications n’affichent que les siennes. | Suit le style WinRust choisi. Remplace Bloc-notes, Calculatrice, regedit, Observateur d’événements, Gestionnaire de périphériques, Gestion des disques et Lecteur Windows Media via IFEO ; la désinstallation les restaure. |
| **rust-settings** | Paramètres en Rust : affichage (résolution, fréquence), son (volume), plan d’alimentation et espace disque, volume par application et choix de périphérique, éclairage nocturne, disposition des écrans par glisser-déposer, cartes réseau, Wi-Fi sur chaque adaptateur (mot de passe ou 802.1X), VPN et proxy, point d’accès mobile (nom, mot de passe), Bluetooth, applications, Windows Update, nettoyage du disque, thème, À propos. La page **Menu contextuel** désactive de façon réversible les ajouts de programmes (effet au redémarrage du gestionnaire de fichiers). Transfert Bluetooth, données reçues/envoyées par adaptateur, applications avec taille et date d’installation. La page **Sécurité** indique l’état de l’antivirus et du pare-feu, lance une analyse rapide, complète ou d’un dossier, met à jour les définitions et liste les détections récentes ainsi que l’état de SmartScreen, de l’intégrité de la mémoire, du démarrage sécurisé et du TPM ; la désactivation de la protection ouvre la fenêtre de Windows. | Aucun changement hormis le fichier et un raccourci. Win+I et les menus de la barre ouvrent cette fenêtre plutôt que Paramètres Windows (quelques pages rares ouvrent encore celles du système). |
| **debloat** | Désactive télémétrie, diagnostics, Copilot, Recall, publicités de Démarrer et exécution d’Edge en arrière-plan. | Services et stratégies du Registre ; valeurs précédentes sauvegardées et restaurées à la désinstallation. **Ligne de commande uniquement :** `install debloat --yes`. |
| **purge** | Supprime les applications préinstallées comme Tiny11 : Clipchamp, News, Weather, superpositions Xbox, Teams, Cortana, Widgets, Skype et autres, ainsi que les tâches de télémétrie. | **IRRÉVERSIBLE, sans annulation.** Applications retirées pour tous les utilisateurs et de l’image ; Store, Paramètres, Démarrer et runtimes conservés. Lancez d’abord `purge.exe` : il ne fait qu’afficher la liste. **Ligne de commande uniquement :** `install purge --yes` (OneDrive et Edge : `purge.exe --apply --onedrive --edge`). |

Sur le bureau WinRust, faites un clic droit dans une zone vide et activez **Use WinRust theme for icon menus** pour appliquer l’apparence active au premier niveau des menus contextuels d’icônes. Cette option est désactivée par défaut et prend effet à la prochaine ouverture d’un menu. Les commandes shell et sous-menus d’extensions conservent leur comportement natif ; les extensions qui dessinent leurs propres éléments continuent de les dessiner.

Chaque modification est réversible : la désinstallation restaure les valeurs antérieures.

## Styles

L’engrenage à gauche de la barre ouvre **Bar settings** ; le style choisi dans la page **Theme** s’applique immédiatement à la barre, au gestionnaire de fichiers (rust-explorer) et à la fenêtre de recherche (Alt+Espace) :

| Style | Apparence |
|---|---|
| **Normal** | Bleu Windows 11, barre en bas. |
| **Terminal** | Vert sur noir, Consolas, angles droits. |
| **Dock flottant** | Barre en forme de pilule au centre ; les fenêtres maximisées occupent tout l’écran, le dock s’efface au-dessus d’elles et revient au bord inférieur. |
| **Mosaïque** | Barre fine en haut, accent ambre, angles arrondis comme Normal ; « Tile the windows » juxtapose les fenêtres ouvertes. |
| **Route blanche** | Ivoire clair et or : triangles low-poly discrets, certains tracés en or, derrière la barre, ses panneaux et rust-settings. |
| **Rubis** | Grenat profond et accent rubis lumineux : dégradé vertical lisse avec léger brillant, derrière la barre et ses panneaux. |
| **Windows 98** (BÊTA) | Gris classique, accent bleu marine, angles droits, Tahoma. Couleurs, angles et police seulement : pas encore de biseaux 3D. |
| **Windows 7** (BÊTA) | Verre bleu façon Aero et texte blanc. |

La fenêtre des paramètres définit aussi la position de la barre (bas, haut, gauche ou droite : sur le côté, elle n’affiche que les icônes et ses panneaux s’ouvrent à côté), la taille des icônes et le masquage automatique. Ctrl+Alt+T juxtapose les fenêtres ouvertes.

Pour suivre l’apparence Windows, ouvrez **Saved looks → Follow Windows** et choisissez une apparence enregistrée pour **Light** et **Dark**. WinRust suit le mode **des applications** de Windows, même si les modes des applications et du système diffèrent. **Use the fixed look** restaure les paramètres manuels précédents. Choisir un thème ou appliquer directement une apparence désactive également le changement automatique.

Le fichier facultatif `%ProgramData%\WinRust\windows-looks.txt` contient `light=<saved look name>` et `dark=<saved look name>`, une entrée par ligne. Une paire incomplète ou une apparence supprimée laisse l’apparence fixe active. Les changements de mode Windows n’écrivent ni dans les apparences enregistrées, ni dans les fichiers d’apparence manuelle.

Le choix est enregistré dans `%ProgramData%\WinRust\style.txt`.

Pour un dock flottant turquoise, ajoutez les deux lignes de [Mist Teal](assets/themes/mist-teal.txt) à `%ProgramData%\WinRust\themes.txt` (fichier texte UTF-8). Ouvrez **Bar settings → Saved looks**, puis choisissez **Mist Teal Light** ou **Mist Teal Dark**.

Activez **Transparent preview background** dans les paramètres de la barre (section transparence) pour rendre translucides les bords d’Alt+Tab et des aperçus de fenêtres de la barre des tâches. Les cartes, titres et miniatures restent opaques. Cette option est désactivée par défaut et indépendante de **Bar opacity**.

## Banc d’essai

Mesures ponctuelles sur une machine (Windows 11 IoT Enterprise 10.0.26300, RTX 4060 Laptop, NTFS). À considérer comme des ordres de grandeur, pas comme des mesures de laboratoire.

| Mesure | Windows | WinRust | Écart |
|---|---|---|---|
| Recherche de fichiers (rust-search sur tout C: contre `dir /s` dans un dossier) | 8 340 ms | 45 ms | **185×** · 99,5 % plus rapide |
| Idem contre `Get-ChildItem -Recurse` | 16 200 – 28 600 ms | 45 ms | **360–636×** · 99,7–99,8 % plus rapide |
| Ouverture d’une fenêtre de dossier (rust-explorer, médiane de 5 essais) | 420 ms | 60 ms | **7×** · 86 % plus rapide |
| Mémoire du shell (topbar + rust-explorer + rs-shell + reshell contre explorer.exe) | 366 Mo | 46 Mo | **8×** · 87 % de moins |
| Idem avec l’index de recherche (53 Mo) | 366 Mo | 99 Mo | **3,7×** · 73 % de moins |
| Taille du binaire du gestionnaire de fichiers (ZIP et 7z inclus) | 3 280 Ko | 1 284 Ko | **2,6×** · 61 % plus petit |
| Taille du binaire du Gestionnaire des tâches | 5 791 Ko | 1 186 Ko | **4,9×** · 80 % plus petit |
| CPU au repos de la barre (topbar optimisé, % d’un cœur) | 0,00–0,10 % (Explorer) | 0,05–0,10 % | comparable à Explorer |
| Copie de 5 000 petits fichiers, ~160 Mo (rust-explorer : IFileOperation, moteur d’Explorer, contre son propre copieur) | 16,3 s | 2,3 s | **7×** · 86 % plus rapide |
| Copie d’un fichier de 1 Go (idem) | 0,58 s | 0,60 s | égalité |
| Compression des mêmes 5 000 fichiers en ZIP (`Compress-Archive` contre Compress to ZIP de rust-explorer) | 48,4 s | 0,75 s | **64×** · 98 % plus rapide |

En bref : **61–99 % plus rapide ou plus compact dans les tests de taille/vitesse, égalité pour le CPU au repos et la copie d’un gros fichier.** Limites : rs interroge un index MFT préconstruit (53 Mo de mémoire), tandis que `dir` et PowerShell parcourent le disque ; explorer.exe fonctionnait encore avec ses fenêtres pendant le test, le gain mémoire est donc légèrement surestimé ; Windows Search et le Gestionnaire des tâches d’origine n’ont pas été comparés. Les essais de copie et ZIP (`cargo test -p rust-explorer --release bench -- --ignored`) ont été exécutés une seule fois sur des données fraîchement écrites : les deux côtés lisaient donc depuis le cache mémoire ; notre ZIP était un peu plus gros (0,9 Mo contre 0,7 Mo), car chaque fichier est compressé sur son propre cœur.

### Charge en arrière-plan

Programmes restant actifs, avant et après la refonte événementielle de v0.5.7, sur la même machine : temps CPU utilisé sur 60 s de bureau inactif (`TotalProcessorTime` du processus), mémoire privée et handles ouverts. « Avant » correspond à la compilation installée juste avant la refonte.

| Programme | CPU inactif avant | CPU inactif après | Mémoire privée avant | après | Handles avant | après |
|---|---|---|---|---|---|---|
| topbar | 6,3 ms/s (0,63 % d’un cœur) | 0,5 ms/s (0,05 %) | 9,2 Mo | 7,7 Mo | 459 | 426 |
| rs-launcher (Alt+Espace, masqué) | 6,3 ms/s (0,63 %) | 0 | 12,7 Mo | 1,4 Mo | 800 | 110 |
| rs-shell | 2,1 ms/s (0,21 %) | 0 | 1,2 Mo | 1,3 Mo | 95 | 102 |
| rs (service d’indexation) | 0 | 0,26 ms/s | 59,6 Mo | 56,7 Mo | 70 | 70 |

Changements : la barre suit les événements de fenêtres au lieu de les énumérer deux fois par seconde et dessine son arrière-plan une seule fois ; rs-launcher ne rafraîchit plus toute la liste des processus toutes les 2 s ; rs-shell ne lance plus reg.exe et ne capture plus l’état des processus. La ligne du tableau précédent sur le CPU au repos a été mesurée autrement, avant ce travail.

## Communauté

<p align="center">
  <a href="https://discord.gg/5H4r7kBsxP"><img src="https://img.shields.io/badge/Discord-communauté%20WinRust-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" height="42"></a>
</p>
---

## Pour les développeurs

### Arborescence
```
src/            l’installateur (plugin-launcher.exe)
  main.rs         table des modules PLUGINS : nom, textes, fonctions install/uninstall, icône
  install/        modifications propres à chaque module et annulation (un fichier par module)
  cli.rs, ui.rs   ligne de commande et fenêtre ; les deux appellent les mêmes fonctions d’installation
common/         winrust-common : changement de langue (t!/tf! : 12 langues), styles et palettes UI, analyseur de sortie reg.exe, lecteur MFT NTFS
plugins/        sources de chaque module, chacun dans son propre crate
ReShell/        reshell (raccourcis du bureau, filet de sécurité de topbar), livré avec topbar
payload.txt     exécutables intégrés à l’installateur et emplacement de sortie de compilation
payload/        exécutables après compilation (hors git)
scripts/        compilation, mise à jour, publication
```
Tout est dans un espace de travail Cargo (un `Cargo.lock`, tous les exécutables dans `target\release`). `plugins/rust-search` et `plugins/chrome-rs` se compilent séparément car ils ont besoin de `panic = "unwind"` (voir `Cargo.toml`).

### Ajouter une langue
`t!("русский", "english", ja: "日本語", pt: "português", zh: "中文", ko: "한국어")` et `tf!(…)` renvoient chaque texte dans la langue active. Le russe et l’anglais sont obligatoires ; les autres sont facultatives (`ja:`, `pt:`, `zh:`, `cs:`, `es:`, `de:`, `fr:`, `tr:`, `tw:`, `ko:`) et, à défaut, l’anglais s’affiche. Les langues sont définies par l’énumération `Lang` dans `common/src/lib.rs`.

### Compilation
Nécessite Windows x64, Rust stable (1.88+) et la chaîne d’outils MSVC.
```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```
Résultat : `target\release\plugin-launcher.exe`, avec tous les modules intégrés. Fermez d’abord tout installateur en cours d’exécution. Tests : `cargo test --workspace` (et `cargo test` dans `plugins\rust-search`). La CI exécute la même commande à chaque push (`.github/workflows/build.yml`).

| Script | Fonction |
|---|---|
| `build-all.ps1` | tout : modules → `payload\` → installateur |
| `build-plugins.ps1` | modules seulement → `payload\` (sans reconstruire l’installateur) |
| `update-plugin.ps1 <plugin>` | recompile et réinstalle un module installé sans reconstruire l’installateur (demande les droits admin via UAC) |
| `user-mode.ps1`, `dev-update.ps1` | mode développeur : exécuter topbar, rust-explorer, rs-shell et reshell depuis `%LOCALAPPDATA%` au-dessus d’Explorer, les remplacer sans droits admin |
| `check.ps1` | clippy et tests des trois projets ; notes pour les agents de code dans [AGENTS.md](AGENTS.md) |
| `bench.ps1` | benchmark de recherche et du Gestionnaire des tâches |
| `publish.ps1`, `release.ps1` | commit et push ; publication GitHub contenant `WinRust.exe` |

### Ligne de commande
Depuis un terminal **avec les droits administrateur** :
```
plugin-launcher list
plugin-launcher install <plugin>... --yes (un ou plusieurs noms, ou `all` pour les composants par défaut ; sans --yes, seuls les avertissements sont affichés)
plugin-launcher install <plugin>...|all --dry-run --json
plugin-launcher update <plugin>|all        (réinstalle depuis payload\ à côté de l’exécutable)
plugin-launcher uninstall <plugin>
plugin-launcher rollback --yes           (tout supprimer)
plugin-launcher try [minutes]            (barre pendant 15 min depuis un dossier temporaire, puis retour à l’état initial)
plugin-launcher autoupdate               (vérification immédiate : commande exécutée par la tâche WinRust-update)
```

Avant l’installation, exécutez `plugin-launcher install rust-explorer topbar --dry-run --json`. La commande écrit un objet JSON sur stdout avec un tableau `components`. Chaque entrée comporte un `order` (commençant à 1), un `name` et un `warning`. Par exemple, `topbar` est listé avant `rust-explorer` même si vous le nommez en second. C’est l’ordre dans lequel `install` traite les composants sélectionnés. Une installation réelle ignore ceux déjà installés. L’aperçu ne modifie ni paramètres ni fichiers, y compris la langue de l’installateur. Utilisez les deux options sans `--yes` ni `--lang`.

Pour inclure `rust-explorer` dans une installation groupée neuve, exécutez `plugin-launcher install all rust-explorer --yes`. Si `topbar` est déjà installé, `rust-explorer` peut être installé seul.
Plusieurs modules d’une commande sont installés dans l’ordre du tableau (topbar avant rust-explorer) ; l’échec d’un module n’interrompt pas les autres. Codes de sortie : 0 succès, 1 erreur (au moins un module en échec), 2 arguments incorrects ou option `--yes` absente. Sans argument, la fenêtre s’ouvre. Journal d’installation : `%ProgramData%\plugin-launcher\install.log`.

### Compatibilité avec les bureaux natifs

Pour les moteurs de fond d’écran et organisateurs de bureau qui ont besoin du bureau de Windows Explorer, la surcouche prend en charge un [mode bureau natif](docs/native-desktop.md) facultatif.
Il conserve la barre et les outils WinRust tandis que Windows gère les icônes et menus du bureau.

### Ajouter un module
1. Créez un crate dans `plugins/<name>` et ajoutez-le à `members` dans le `Cargo.toml` racine.
2. Ajoutez une ligne à `payload.txt`.
3. Créez `src/install/<name>.rs` avec les fonctions install/uninstall (et une ligne `mod` dans `src/install/mod.rs`). Sauvegardez les valeurs d’origine avant toute modification pour pouvoir les restaurer à la désinstallation.
4. Ajoutez une entrée à `PLUGINS` (`src/main.rs`). La fenêtre, sa hauteur et la ligne de commande la détectent automatiquement.

## Licence

Sous licence au choix, [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE).

---

<p align="center">
  <img src="assets/logo.svg" alt="" width="42"><br>
  <sub>Réalisé avec Rust · <a href="https://discord.gg/5H4r7kBsxP">Discord</a> · <a href="https://github.com/Lemxy/WinRust/issues/new">Signaler un bug</a> · Ajoutez une étoile au dépôt si WinRust vous est utile</sub>
</p>

<p align="center">Questions, aide, idées et configurations : échangez avec les autres utilisateurs et le développeur, en anglais et en russe.</p>

- **Un bug ou une idée de fonctionnalité ?** [Ouvrez une issue](https://github.com/Lemxy/WinRust/issues/new). Indiquez votre version de Windows et les modules installés ; si l’installateur est concerné, joignez la fin de `%ProgramData%\plugin-launcher\install.log`. Anglais ou russe, les deux conviennent.
- **Les pull requests sont les bienvenues.** Une correction ou une fonctionnalité par PR, compilée et testée (`cargo test --workspace`). Les grandes PR mêlant de nombreux changements sont difficiles à relire et seront fermées.
- **Les traductions** sont dans le code : macros `t!` / `tf!` dans `common/`. Pour une nouvelle langue, ajoutez-la là et traduisez chaque texte.
