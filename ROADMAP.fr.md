# WinRust : feuille de route

(Русская версия : [ROADMAP.ru.md](ROADMAP.ru.md) · [Version anglaise](ROADMAP.md))

Chaque élément indique le niveau de vérification : **tests** (tests unitaires), **compilé** (compile, jamais exécuté), **exécuté** (essayé manuellement sur un système réel), **e2e** (installation/désinstallation complète sur un système réel).

## Terminé

### v0.8.5

- **Nouveautés** (*compilé, tests ; jamais exécuté sur un système réel*) : panneau du presse-papiers sur Win+V avec images et épingles (#661) ; thème Oxid « Liquid Glass » (BETA) avec ses réglages (#735, #802) ; recherche dans les fichiers avec `text:` ; page Sécurité dans les Paramètres ; rust-explorer : F3, Alt+D, Maj+glisser, taille d'affichage avec Ctrl+molette, groupes par date en vue icônes, épingles d'accès rapide déplaçables ; Démarrer liste les applications comme celui de Windows ; le réseau par processus du gestionnaire des tâches est activé par défaut.
- **Corrections** (*compilé, tests ; jamais exécuté sur un système réel*) : la tâche de mise à jour automatique est de nouveau créée (elle ne l'était pas en v0.8.4) ; le bureau ne plante plus au démarrage (#724) ; les mises à jour partielles sont relancées (#648) ; Win et Alt+Tab atteignent les clients de bureau à distance (#778).

### v0.8.4

- **Corrections issues d’une revue complète** (*tests, analyseurs testés avec des données aléatoires ; non lancé sur un système réel*) : le nettoyeur de disque ne supprime qu’après une réponse comprise ; jonctions de dossiers à la suppression depuis la Corbeille, au nettoyage et au déplacement ; le navigateur ne plante plus sur une couleur invalide ou un CSS très imbriqué.

### v0.8.3

- **topbar** (*compilé ; pas essayé sur un système réel*) : réglage **Taille des icônes d’application** dans Bar settings → Position and size (Auto suit Icons, ou 16 / 20 / 24 / 28 / 32 px ; icônes rechargées à cette taille pour rester nettes). **Dynamic Island** : nouvelle page de paramètres pour activer une pilule noire au centre du haut de l’écran ou une encoche au bord supérieur. En mode compact, elle affiche l’horloge, ou un égaliseur et le titre pendant la lecture ; au survol, elle montre heure, date, morceau avec précédent / lecture-pause / suivant et batterie. Un clic la maintient ouverte, un clic droit la replie en ligne fine (ou automatiquement après inactivité, en option), un nouveau morceau l’ouvre 3 s ; elle se masque devant les applications plein écran. L’alpha par pixel lisse ses coins ; au repos, elle ne se redessine qu’une fois par seconde. Le masquage automatique peut n’agir que lorsqu’une fenêtre recouvre la barre ; opacité réduite n’affecte que le fond, pas les icônes ni le texte (depuis #465).

### v0.8.2
- **Corrections et contributions** (*compilé, tests ; pas essayé sur un système réel*) : pastilles de Bar settings réactives (#420) ; confirmation avant remplacement de fichiers par collage (#433) ; l’installateur ne supprime plus votre propre WizTree (#410) ; démarrage sans wlanapi.dll (#390) ; volume suivant le périphérique par défaut (#360) ; Win+E, Win+L et changement de langue (#452, #450, #400) ; Paramètres depuis le menu du bureau (#412) ; Explorer lancé en premier à l’ouverture de session lorsqu’il reste le shell ; noms des dispositions clavier (#460) ; option « ne jamais regrouper » (#427) ; déplacement des icônes de notification sans bouton milieu (#402) ; masquage de Terminer le processus (#475) ; Ctrl+W partout dans rust-explorer ; connecter un lecteur réseau (#23) ; mode bureau natif facultatif pour moteurs de fond d’écran (#416).

### v0.8.1
- **Corrections** (*compilé, tests ; pas essayé sur un système réel*) : menu contextuel du bureau (#359) ; exécuter une nouvelle tâche sans Explorer comme shell (#354) ; Centre de mobilité et Veille prolongée dans Win+X (#337, #364) ; barre Windows restaurée après désinstallation (#324) ; lfsvc actif pour que Windows liste les réseaux Wi-Fi (#279) ; volume 0 coupe le son (#340) ; transfert Bluetooth (#341) ; paramètres de langue sans Explorer (#328) ; Gestionnaire des tâches au premier plan (#272) ; rangée entière des applications centrée (#347, #362, #363) ; options de survol Alt+Tab (#343) et bannière de la boutique Démarrer (#352) ; aperçus au clic pour plusieurs fenêtres (#358) ; taille et date d’installation des programmes, tri par date (#357) ; option d’affichage des fenêtres propres à chaque écran (#350, non essayé sur deux écrans) ; clic sur notification pour son texte complet (#339) ; application directe de la couleur personnalisée à la liste et à l’adresse de rust-explorer (#355) ; bouton VPN dans la liste réseau (#340) ; masquage auto suspendu quand icônes cachées ou menu de notification ouvert (#345) ; lettres du menu Win+X (#321) ; dialogue Windows en cas d’échec de renommage et données réseau reçues/envoyées (#385) ; capture de région avec PrtSc (#326) ; coins lisses du dock flottant sous Windows 11 (#349) ; attente infinie du point de restauration supprimée (#331).
- **Demandes issues des tickets** (*compilé, tests ; pas essayé sur un système réel*) : dossiers d’applications dans Démarrer (#273) ; saisie dans le champ de recherche (#228) ; widgets CPU/mémoire (#205) ; icônes de notification sur chaque barre (#305) ; clic milieu-déplacement pour envoyer une fenêtre à l’écran suivant (#314) ; page de menu contextuel dans rust-settings (#300) ; rust-explorer seul à côté de la barre Windows, `rust-explorer-app` (#196) ; tchèque avec anglais pour les textes non traduits (#259) ; Affichage, Personnalisation et commandes cmd / PowerShell administrateur dans les menus du bureau/dossier (#333) ; paramètres de barre dans leur propre fenêtre.


### v0.8.0
- **Tickets, barre** (*compilé, tests ; pas essayé sur un système réel*) : notifications contextuelles sans Explorer (#223) ; surcouche de capture sans clignotement (#224) ; vignette éclairage nocturne modifiant le filtre WinRust Settings sans Explorer (#225) ; Démarrer avant Recherche (#226) ; champ large (#228) ; taille du texte (#240) ; transfert de fenêtre vers l’écran suivant (#314) ; menus longs adaptés aux petits écrans ; connexion Wi-Fi par mot de passe et Windows 10 antérieur à 2004 (#318) ; clics de notification dans Tauri (#316, #329) ; touche Win bloquée et latence clavier (#308) ; fenêtres maximisées sans redimensionnement infini (#312) ; fermer la barre rétablit Explorer (#302) ; notifications effacées qui le restent (#315) ; indication si Windows masque les réseaux Wi-Fi (#279) ; autres applis conservées dans Démarrer après épinglage (#273) ; caret dans la carte de recherche (#235) ; masquer Recherche, Vue des tâches et engrenage, paramètres dans le menu (#277, #306) ; bouton clavier tactile (#195) ; grandes cartes Alt+Tab (#190) ; suppression sûre (#303) ; redémarrage avancé et UEFI (#270) ; panneaux classiques dans recherche Démarrer (#307) ; délai de masquage auto et lettres Win+X (#321).
- **rust-explorer** (*compilé, tests ; pas essayé sur un système réel*) : téléphones ouvrables et fichiers copiables dans les deux sens (#319, #160) ; icônes du bureau immédiates (#267) ; bouton de menu de dossier (#320) ; Corbeille, WSL et OneDrive dans le volet gauche (#283, #321) ; ouvrir dans Terminal / VS Code (#276) ; fenêtre unique (#313) ; défilement du volet gauche (#326).
- **Recherche et installateur :** résultats hors thread UI (#255) et au premier plan (#272) ; version de l’installateur (#290) ; avertissement purge pour les applis que Windows refuse de retirer (#296) ; pas de fenêtre parasite si Explorer ne démarre pas pour Paramètres (#328).

### v0.7.2
- **Corrections de tickets** (*compilé, tests ; la plupart pas encore essayées sur système réel*) : échec d’installation de rust-search et blocage désinstallation corrigés quand Windows refuse la valeur de recherche barre (#299) ; debloat garde l’annulation si journal illisible (#212, merci @morfidon) ; fenêtres maximisées conservées dans zone de travail (#268, #293, merci @2sulraw) ; Corbeille déplaçable et fichiers glissables hors de celle-ci (#261, #282) ; bureau suit nouveaux fichiers sans F5, garde sa disposition et évite la barre latérale (#286, #288, #295) ; F2 renomme (#285) ; défilement conservé après suppression (#281) ; Ctrl+A/C/X/V dans recherche, fermeture au clic extérieur (#289, #292) ; bouton recherche relance rs-launcher (#291) ; barre revient après vidéo plein écran et fenêtre activée au dépôt de fichier sur son bouton (#269, #265) ; barre se restaure si masquée/déplacée (#287) ; WinRust Disk suit le style et a une icône (#301) ; « Ouvrir cmd ici » dans rust-explorer (#278, merci @2sulraw).

### v0.7.1
- **Paramètres simplifiés :** engrenage vers une page courte avec valeurs actuelles ; pages pour position, taille (barre et icônes), boutons (centrés ou à gauche, Démarrer avec eux ou seul au coin), fenêtres et écrans. Templates renommés Saved looks.
- **Corrections :** menu de paramètres ne fait plus planter une barre latérale (#271) ; éléments masqués dans menu contextuel (#264) ; applets (`mmsys.cpl`, `firewall.cpl`) accessibles depuis Recherche et Exécuter (#263) ; Gestionnaire des tâches active sa fenêtre existante (#172) ; langue Windows par défaut jusqu’au choix utilisateur (#172) ; multiplicateurs ajoutés au benchmark du README (#258).

### v0.7.0
- **Langage de mods 2** : blocs sans `;` (`hotkey "Win+D" { }`, `every 5.min { }`, `at "09:00" { }`, `on window_opened(w) { }`, `widget "CPU" 2.sec { }`, `search q { }`, `expand ";mail" { }`) ; permissions d’en-tête (`clipboard`, `windows`, `system`, `keyboard`, `net:<host>`) montrées avant installation ; contrôle des fenêtres ; CPU/mémoire/batterie et touches multimédia ; `fetch` HTTPS avec `parse_json` ; paramètres, mémoire et journal des mods ; widgets topbar et lignes recherche ; expansions de texte ; erreurs avec ligne et suggestion ; `rs-launcher --check` ; boutons journal/paramètres, **New mod** depuis modèle. *compilé, tests sandbox/permissions/syntaxe/erreurs ; pas essayé sur système réel*
- **Langue à chaud :** programmes actifs suivent le changement en une seconde sans redémarrage. Textes non traduits corrigés ; mods de démarrage retirés de la boutique. *compilé, tests ; pas essayé sur système réel*
- **Carte de recherche comme barre de commandes :** Win+S l’ouvre si rs-launcher fonctionne ; calculatrice (Entrée copie), outils/paramètres par nom, `kill <name>`. *compilé, tests ; pas essayé sur système réel*

- **Essai :** `plugin-launcher try [minutes]` et **Try for 15 minutes without installing** : barre lancée depuis dossier temporaire puis fermée, `topbar --restore` rétablit la barre Windows. *compilé ; pas essayé sur système réel*
- **rust-explorer, Corbeille (#219)** : Corbeille sur bureau (suppression par dépôt, icône vide/pleine) et fenêtre dédiée : restaurer, tout restaurer, suppression définitive, vider, recherche, colonnes triables. Tri mémorisé (#218), Maj+clic droit copie chemin (#239) ; PR @cute-johnny : champ de nom à la création (#249), « Afficher dans le dossier » défile jusqu’au fichier (#250), survol sans sélection (#247). *compilé, tests ; fenêtre essayée, PR testées par auteur*
- **Corrections :** barre Windows masquée sur tous écrans (#252), fenêtre maximisée encadrée non prise pour plein écran (#237), applis lancées au premier plan (#207), boutons redémarrer/arrêter désactivables (#208), grandes cartes Alt+Tab (#190), Wi-Fi conservé si Windows refuse les détails (#174), police glyphes liée à taille icônes (#236, @enthonyaraujo) ; applis Store sans Explorer (#242, @ErrrChill) ; touches reshell fonctionnent au-dessus d’autres applis. Placeholder chrome-rs retiré. *compilé, tests ; pas tout essayé sur système réel*

### v0.6.0
- **Pull requests :** barre en haut, taille icônes et échelle du bureau réglables, raccourci mosaïque (#112, @NasirAldeen) ; Démarrer à l’extrême gauche (#181, @cute-johnny) ; boutons réorganisables (#73, @GuilhermeProvenci) ; téléphones/appareils photo portables et éjection (#19, @anasssssssss1) ; cellules horloge/groupe droit adaptées au contenu (#135, @kingfree) ; jeux plein écran préservés avec Alt+Tab (#197), masquage barre selon type de plein écran (#193), libération souris (#194), dialogues Windows visibles sans Explorer (#192), @2sulraw ; Alt+F4 bureau ouvre arrêt et tests matériel sur tout GPU (#201-202, @ZyyXD1) ; jeton session pour applis élevées et demande admin unique pour WinRust Disk (#142, #146, @Tkyoxx) ; « Afficher dans le dossier » Chrome immédiat (#203, @ErrrChill) ; sauvegardes conservées si restauration Explorer échoue (#55), services et AutoRestartShell restaurés (#48-49, @morfidon). *compilé, tests ; certaines fonctions seulement essayées*
- **Notifications (#126)** : trois notifications Windows récentes sous le calendrier, suppression et Tout effacer. *compilé, tests ; accès sondé, panneau non essayé*
- **Corrections :** fond actualisé sans redémarrage (#188) ; Alt+F4 bureau (#189) ; dialogues Windows visibles sans Explorer (#191) ; lecteurs actualisés (#186) ; dépôt de fichiers sur dossiers/bureau/volet (#187) ; épingle unique par AppUserModelID (#198) ; icônes masquées sans scintillement (#199). *compilé, tests ; pas essayé*
- **Barre multi-écrans (#124)** : barre sur chaque écran avec Démarrer, épingles, fenêtres, horloge/calendrier ; réserve sa bande, se masque au plein écran/masquage auto, désactivable. Pas de zone de notification, groupe système, infobulles, aperçus ni menus d’applications ; barre latérale/dock simples bandes. *compilé, tests ; pas essayé*
- **Autres demandes :** icônes bureau secondaires (#125) ; rust-explorer suit le simple clic Windows, remonte au clic vide et affiche aperçu images/vidéos au survol (#139) ; vignettes rapides réordonnables (#166). *compilé, tests ; pas essayé*
- **Performances :** profil Game applique EcoQoS et priorité basse aux processus d’arrière-plan (>½ cœur), restaure ensuite ; debloat `background` et `vbs` (désactivation VBS/intégrité mémoire après confirmation et redémarrage). *tests ; dry-run seulement, profil non testé en jeu*
- **Moins de processus :** topbar WMI/COM pour luminosité et ligne de commande ; debloat API Win32 registre/services ; rs-shell lit clés Run nativement ; rtaskmgr EvtQuery et terminaison native. *tests lectures WMI/registre/services/journal ; luminosité non vérifiée sur écran adapté*
- **Retiré :** rs-debloat, rs-top inutilisés et dépendance `sysinfo` de rust-search. *compilé*


### v0.5.9
- **Pull requests :** pression seule de Win n’ouvre plus aussi Démarrer Windows (#182), clic milieu dossier ouvre onglet arrière-plan (#180), @2sulraw ; retrait bouton d’application, `ITaskbarList` (#163), journal sur volume sans journal (#143), confirmation réduction en zone notification (#145), @Tkyoxx ; fenêtres liées à épingle File Explorer (#168), @GuilhermeProvenci.
- **Corrections :** Alt+Tab ne choisit plus fenêtre sous pointeur immobile (#183, #116) ; détails Performance adaptés aux fenêtres étroites (#170) ; saisie sélectionne ligne correspondante (#130) ; rs-shell attend fin programmes Explorer (#159) ; WinRust dans Applications installées (#178). *compilé, tests ; pas essayé*
- **Nouveautés :** rust-explorer : désactiver « Dossiers en premier » (#162), tailles calculées en arrière-plan (#147), double clic vide remonte (#139), menu coloré avec tri. topbar : vignettes Point d’accès/Éclairage nocturne/Projection et lecteur multimédia (#176, #166) ; boutons Redémarrer/Arrêter confirmés (#173) ; historique texte Win+V sans Explorer (#171) ; aimantation facultative (#133). *compilé, tests ; éclairage utilise blob CloudStore non documenté*

### v0.5.8
- **Corrections :** recherche non bloquée par fichiers cloud/hors ligne (#134) ; IME sous texte (#138) ; second clic ferme panneaux horloge/Wi-Fi/volume/batterie (#140) ; fenêtres en attention signalées (#129) ; épingles séparées par AppUserModelID (#132) ; icônes notification Explorer affichées (#127) ; Vue des tâches avec grille maison sans Explorer (#120) ; menu bureau sur écran secondaire (#125). *compilé, tests ; cas IME/imprimante non essayés*
- Win+E et rs-shell ne lancent plus anciens binaires `%LOCALAPPDATA%\plugin-launcher\bin`. *exécuté*
- Releases limitées à `WinRust.exe` et manifeste signé ; autoupdater actualise modules une fois par version. *compilé ; premier essai réel avec cette release*


### v0.5.7
- **Charge réduite :** topbar suit événements WinEvent, met en cache ID/icônes, dessine fond/polices une fois ; surveillance pointeur seulement si nécessaire. CPU inactif 6,3 → 0,5 ms/s. rs-launcher termine SearchHost sur événement (6,3 ms/s → 0, 800 → 110 handles, 12,7 → 1,4 Mo privés). rs-shell sans reg.exe/snapshots (2,1 ms/s → 0). Gestionnaire des tâches vérifie toutes les 5 s ; index recherche 12 → 10 octets. *mesuré dans README*
- **Assistant d’installation :** assistant sombre, Express ou Custom, progression/résultats. *compilé ; captures vérifiées sauf progression*
- Paramètres ouverts sans Explorer ; Win+R, Win+X et recherche Démarrer fonctionnent via composants dédiés. *compilé, installé ; touches non vérifiées*
- Communauté : chinois simplifié (#104), touche Win ignorée (#119), aperçus nets (#128), jeton utilisateur (#114).

- **Boutique de mods (#39)** : fenêtre dédiée, épinglée en haut de Démarrer et accessible via `mods` ; cartes Installer/Supprimer, onglets, recherche. Mods : commandes, raccourcis, démarrage (`.txt`) et scripts (`.rhai`, Rhai sandboxé, sans programmes/fichiers/réseau/imports, limite d’opérations). Signature SHA-256 des mods validés via `scripts\sign-mods.ps1`, `mods/verified.txt` + `.sig` ; WinRust rejette les octets modifiés. CI vérifie catalogue et scripts. *compilé, tests ; non essayé sur système réel, nécessite `mods/` sur main*

### Installateur
- Un `plugin-launcher.exe` contient tous les modules (décompressés dans Program Files, pas `%TEMP%`), CRT statique, fenêtre Win32/GDI sombre. *exécuté*
- Installer WinRust ajoute les modules manquants en ordre (topbar avant rust-explorer), met à jour si tout est présent ; Remove all désinstalle à l’inverse. *compilé*
- Installation échouée annule ses changements (sauf mise à jour existante) ; valeurs originales sous `HKLM\SOFTWARE\plugin-launcher\<plugin>` restaurées à la désinstallation ; erreurs non fatales journalisées `%ProgramData%\plugin-launcher\install.log`. Point de restauration avant installation. *compilé*
- Sélection de composants/CLI ; module échoué ou ignoré n’interrompt pas les autres. Windows Search absent sur LTSC = avertissement. *compilé*
- Paramètres utilisateur associés à la session même si UAC reçoit identifiants d’un autre administrateur (HKU\SID) ; si utilisateur introuvable, installation s’arrête avant toute écriture. *tests, compilé*
- Un bouton installe manquants et met à jour présents. CLI `list | install <plugin>...|all --yes | update <plugin> | uninstall <plugin> | rollback --yes`, codes 0/1/2 ; interface et CLI partagent les fonctions. *partiellement exécuté*
- `update` et `scripts\update-plugin.ps1` réinstallent depuis `payload\` sans rebuild. *exécuté*
- Anglais par défaut ; choix langue installateur/barre sauvegardé sous `%ProgramData%\WinRust\lang.txt`. *tests*
- Correctifs v0.3.0 : rs-du conserve quarantaine ; restaurations des paramètres Explorer/Task Manager ; Windows Search rétabli avant retrait rust-search ; DiagTrack laissé à debloat ; parseur reg testé. *tests, compilé*
- Paramètres Store ouverts sans Explorer via helper, puis retour à rust-explorer ; processus bloqué arrêté. *compilé, essayé manuellement*
- Architecture : workspace Cargo, `install/`, `cli.rs`, `ui.rs`, `winrust-common`, `payload.txt`, CI GitHub Actions. *tests*

### Modules
- **rust-search** : recherche NTFS + Alt+Espace ; désactive WSearch, bloque SearchHost, masque recherche barre. Résultats : renommer, Corbeille, suppression définitive et nettoyage registre après confirmation, sauvegarde préalable. *tests, exécuté*
- **rtaskmgr-win32** : remplace Gestionnaire des tâches via IFEO Debugger sans modifier taskmgr.exe ; panic journalisé et ouverture du Gestionnaire réel. *tests, exécuté*
- **topbar** : barre style Windows 11 ; `topbar.exe --restore` la rétablit. Avec elle : reshell, rs-du, profil PowerShell. *exécuté*
- **reshell** : restaure barre si topbar absente deux contrôles (~10 s). Win+D, Win+I, Win+E sans Explorer. *tests ; arrêt forcé non essayé*
- **Styles** : Normal, Terminal, Dock flottant, Mosaïque ; actualisation barre, rust-explorer et recherche via style.txt. *exécuté*
- **topbar, apparence :** icône réseau, panneau Wi-Fi, menus avec raccourcis, choix de langue de saisie, animation notifications. *exécuté*
- **rust-explorer** : gestionnaire onglets, icônes, opérations IFileOperation, menus shell, glisser-déposer, bureau ; rs-shell remplace Explorer et ajuste services. *tests, exécuté*
- **rs-du** : nettoyage disque (MFT, caches, `target`/`node_modules`, Corbeille, quarantaine 30 j). *tests*
- **wiztree** : carte d’occupation MFT. *tests de mise en page ; disque réel non testé*
- **photoview** : visionneuse WIC, rotation EXIF, entrée « Ouvrir avec ». *exécuté ; orientations 5 et 7 non vérifiées*
- **wintools** (non installé par défaut) : bloc-notes, calculatrice, registre, événements, périphériques, gestion disques non système, lecteur multimédia, notifications/historique. *compilé, tests ; fenêtres ouvertes une fois, actions non essayées*
- **debloat** : services/règles télémétrie, Copilot, Recall, pubs, Edge arrière-plan ; annulation dans `%ProgramData%\winrust-debloat\undo.txt`. *dry-run seulement*
- **purge** : retire applis Store et tâches télémétrie ; OneDrive/Edge sur option. Irréversible, journal `%ProgramData%\winrust-purge\removed.txt`. Liste par défaut, `--ask`, `--apply`. *tests, dry-run ; application non essayée*

## À venir (dans l’ordre)

0. **Personnalisation du shell par scripts** (#39, à la Windhawk) : la boutique de mods pour commandes et scripts est en place (voir ci-dessus). Prochaine étape : fonctions de script pour la barre, le menu Démarrer et le gestionnaire de fichiers ; cela nécessite d’abord un bac à sable et une API stable des composants du shell.
0. **Téléphones dans rust-explorer : le reste** (#2) : parcourir un téléphone et ouvrir ses fichiers fonctionne (#19, via le shell), et le menu contextuel du volet gauche permet d’éjecter un lecteur. La copie vers et depuis le téléphone est faite (#160). Restent : déplacer (Couper colle une copie), tester en conditions réelles la suppression et le glisser-déposer, et ajouter une icône de retrait sécurisé dans la zone de notification (le menu de la barre l’a déjà).
0. **Désépingler en faisant glisser un bouton hors de la barre** (#6) : le réordonnancement par glisser-déposer existe (#73), mais pas le désépinglage en faisant glisser une épingle hors de la barre.
0. **Thèmes Windows 98 / 7, le reste** (#101) : couleurs, angles et police sont faits ; les biseaux 3D en relief / en creux et les séparateurs gravés ne sont pas encore dessinés.
0. **Win+.** (#65) : panneau emoji sans Explorer (Win+V dispose déjà de notre historique du presse-papiers). C’est une fonction du shell Windows ; il faut donc créer notre propre panneau.
0. **topbar : conserver les arguments des épingles** (#79) : épingler une application en cours d’exécution perd ses arguments, ce qui fusionne les profils de navigateur en une seule épingle ; il manque aussi le choix de fenêtre lorsqu’une application en a plusieurs. Une pull request est la bienvenue.
0. **topbar : Snap Assist** (#78) : zone de dépôt plus large, aperçu pendant le déplacement et étape de suggestions de Windows 11 lors de l’ancrage des fenêtres. Une pull request est la bienvenue.
0. **rust-explorer : réseau et barre de défilement** (#75) : une entrée Réseau (partages, ordinateurs) et une barre de défilement visible pour les longues listes du volet gauche (déjà défilable à la molette).
1. **Tester sur une machine virtuelle Windows 11 vierge** : installation, désinstallation, restauration et redémarrage pour chaque module. Rien n’a encore été vérifié sur une autre machine.
2. **Un journal d’annulation commun à tous les modules** : avant chaque modification (valeur de registre, service, fichier), écrire l’état « avant → après » ; la désinstallation et la restauration le rejouent à l’envers. Remplacerait la désinstallation écrite à la main pour chaque module. Nécessite d’abord l’étape 1 et une migration des installations de la version actuelle.
3. **Registre via l’API Win32** (`RegGetValueW` / `RegSetValueExW`) au lieu d’exécuter `reg.exe` et d’en analyser la sortie : debloat et rs-shell sont terminés (`common::reg`, `common::svc`), l’installateur (`src/install/`) utilise encore `reg.exe` et `sc.exe`.
4. **Publications** : SHA-256 à côté de l’exécutable, version dans la fenêtre, vérification des mises à jour.
5. **Signature de code** (supprime l’avertissement SmartScreen et une partie des faux positifs antivirus).
6. **Profil PowerShell** : installation facultative de rg/fd/bat/eza/zoxide via winget (case à cocher dans les paramètres de topbar).
7. **chrome-rs** : une véritable installation lorsque le navigateur sera prêt (voir `plugins/chrome-rs/ROADMAP.md`).
9. **Lecteurs non NTFS** dans rust-search (actuellement ignorés).

## Limites connues
- Les composants système sont désactivés ou contournés (de manière réversible), pas supprimés : supprimer complètement `taskmgr.exe` ou Windows Search casserait les protections du système.
- Les droits administrateur sont requis.
- Sans topbar, Win+S et Démarrer ouvrent toujours Windows Search.
- Lorsque rust-explorer sert de shell, les applications du Store hébergées par Explorer (pages des Paramètres Windows absentes de rust-settings, fenêtre de connexion Microsoft dans Outlook/Teams, #98, #109) nécessitent qu’Explorer soit lancé ; connectez-vous une fois avec Explorer comme shell.
