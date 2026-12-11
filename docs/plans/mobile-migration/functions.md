# v1 function list (context, not a contract)

Copied on 2026-12-10 from the handbook's `restart/functions-and-mockups.md` §1, keeping the
functions marked *oui* (v1) or *peut-être* (to decide). Luca decides; a slice that needs to add,
remove or change a function asks him first. The status is never written here as "done": a
function is done when it is a case of the core's `Function` enum and `scripts/mobile/prove.sh`
passes for it on both platforms.

The handbook's `restart/decisions.md` wins over this list: the first launch has two buttons,
"Open folder…" then "Open documentation", and the app opens only the desktop's file types
(VF-25 is left out).

## 1.1 Coffres et fichiers (26)

| ID | Function | v1 |
|---|---|---|
| VF-01 | Premier lancement sans coffre : un écran, un bouton « Open folder… » | oui |
| VF-02 | Ouvrir un dossier comme coffre, accès gardé d'un lancement à l'autre | oui |
| VF-03 | Changer de coffre : le nom du coffre, en haut de la sidebar, ouvre les récents | oui |
| VF-04 | Retirer un coffre des récents | oui |
| VF-05 | Coffre « Datalith Documentation » intégré | oui |
| VF-06 | Lecture seule : badge « Read only », aucune action d'écriture | oui |
| VF-07 | Coffre devenu inaccessible : signalé, on peut le rechoisir | oui |
| VF-08 | Ouverture d'un coffre : téléchargement iCloud puis indexation, avec compteurs | oui |
| VF-09 | Arbre : dossiers dépliés sur place, état mémorisé par coffre | oui |
| VF-10 | Fichier ouvert surligné et amené à l'écran | oui |
| VF-11 | Nouvelle note | oui |
| VF-12 | Nouvelle liste todo | oui |
| VF-13 | Nouvelle Base | oui |
| VF-14 | Nouveau dossier | oui |
| VF-15 | Renommer, avec réécriture des liens et toast « N links updated » | oui |
| VF-16 | Déplacer par la feuille « Move to… » : un tap sur le dossier | oui |
| VF-17 | Déplacer par glisser-déposer dans l'arbre | peut-être |
| VF-18 | Dupliquer | oui |
| VF-19 | Supprimer, sans confirmation, avec toast « Undo » | oui |
| VF-20 | Copier le chemin relatif au coffre | oui |
| VF-21 | Barre d'outils de la sidebar : New note, New folder, Rename, Settings | oui |
| VF-22 | Appui long sur un fichier ou un dossier : feuille d'actions | oui |
| VF-23 | Appui long sur le vide de l'arbre : créer à la racine | peut-être |
| VF-24 | Appui long sur « New note » : New todo list, New base | peut-être |

## 1.2 Lecture (10)

| ID | Function | v1 |
|---|---|---|
| LE-01 | Rendu Markdown : titres, gras, italique, listes imbriquées, code, citations, filets | oui |
| LE-02 | Tableaux, avec leur propre défilement horizontal | oui |
| LE-03 | Images dans la note ; une image absente laisse un repère | oui |
| LE-04 | Carte des propriétés (front matter) : clés, valeurs, booléens, listes | oui |
| LE-05 | Propriétés invalides : signalées, le reste de la note s'ouvre | oui |
| LE-06 | Cocher une tâche Markdown sans quitter la lecture | oui |
| LE-07 | Sélectionner et copier du texte en lecture | oui |
| LE-08 | Visionneuse d'image : ajustée, pincer jusqu'à 8×, double tap, déplacer | oui |
| LE-09 | Toucher une image de la note l'ouvre dans la visionneuse | peut-être |
| LE-10 | Fichier ou image illisible : un message à la place du contenu | oui |

## 1.3 Édition et clavier (19)

| ID | Function | v1 |
|---|---|---|
| ED-01 | Bouton Edit / Read dans la barre du bas (crayon, œil) | oui |
| ED-02 | Double tap sur le texte : édite à l'endroit touché | oui |
| ED-03 | Éditeur du Markdown source, avec coloration légère | oui |
| ED-04 | Sauvegarde automatique : 600 ms après la frappe, et en sortant | oui |
| ED-05 | Brouillon restauré, copie en cas de conflit, suivi d'un renommage fait ailleurs | peut-être |
| ED-06 | Barre du clavier, défilante, ✓ épinglé à droite | oui |
| ED-07 | Touches Annuler et Rétablir | oui |
| ED-08 | Touches Gras et Italique ; la même touche retire | oui |
| ED-09 | Touche Titre : #, ##, ###, puis rien | oui |
| ED-10 | Touche Tâche : `- [ ]` | oui |
| ED-11 | Touche Wikilien : `[[ ]]` | oui |
| ED-12 | Touches Indenter et Désindenter | oui |
| ED-13 | Touche ✓ : enregistre, baisse le clavier, revient en lecture | oui |
| ED-15 | Suggestions de wikiliens au-dessus du clavier, dès 3 caractères | oui |
| ED-16 | Retour continue une liste ou une tâche ; sur un élément vide, il en sort | oui |
| ED-17 | Clavier du système intact : autocorrection, prédictions, dictée, poignées | oui |
| ED-18 | Modifier les propriétés dans la source : double tap sur la carte, curseur sur la ligne | oui |

## 1.4 Recherche (8)

| ID | Function | v1 |
|---|---|---|
| RE-01 | Tirer le contenu vers le bas révèle la recherche | oui |
| RE-02 | Recherche du desktop : noms et contenus, une seule liste classée | oui |
| RE-03 | Ligne de résultat : icône, nom, extrait surligné, score coloré | oui |
| RE-04 | Champ vide : les 20 fichiers récents du coffre | oui |
| RE-05 | Indices : rien à montrer, moins de 3 caractères, aucun résultat | oui |
| RE-06 | Index en cours, index en échec, recherche en cours | oui |
| RE-07 | Ouvrir un résultat ferme la recherche ; Cancel ou un balayage vers le haut aussi | oui |

## 1.5 Todo (18)

| ID | Function | v1 |
|---|---|---|
| TD-01 | Liste : case, pastille de priorité colorée, date, pastilles +projet et @contexte | oui |
| TD-02 | Cocher et décocher une tâche, par la case seulement | oui |
| TD-03 | Champ « Add a task… » toujours visible ; Retour crée et garde le clavier | oui |
| TD-04 | Feuille de tâche : modifier le texte | oui |
| TD-05 | Feuille de tâche : choisir la priorité (None, A à E) | oui |
| TD-06 | Feuille de tâche : monter ou descendre la priorité d'un cran | peut-être |
| TD-07 | Feuille de tâche : date de création, avec sélecteur et effacement | oui |
| TD-08 | Feuille de tâche : ajouter une sous-tâche | oui |
| TD-09 | Feuille de tâche : supprimer, avec toast « Undo » | oui |
| TD-10 | Replier et déplier les sous-tâches | oui |
| TD-11 | Filter : All, Incomplete, Completed, Priority A, B, C | oui |
| TD-12 | Sort : Priority, Date, Description, Project, Context ; croissant ou décroissant | oui |
| TD-13 | Champ « Search tasks… » dans la liste | oui |
| TD-14 | Toucher une pastille de tag filtre la liste ; puce effaçable en haut | oui |
| TD-16 | Barre de progression « n of m completed » | peut-être |
| TD-17 | Liste illisible signalée ; liste modifiée ailleurs signalée | oui |

## 1.6 Bases et kanban (22)

| ID | Function | v1 |
|---|---|---|
| BA-01 | Ouvrir une Base ; états chargement, erreur de définition, aucun fichier | oui |
| BA-02 | Sélecteur de vues « Nom de la vue ⌄ » | oui |
| BA-03 | Vue Table : colonne du nom épinglée, défilement horizontal | oui |
| BA-04 | Groupes avec compteur ; résumés par groupe et au pied | oui |
| BA-05 | Vue Liste : marqueurs, propriétés indentées, bloc Summary | oui |
| BA-06 | Vue Cartes : couverture, nom, une ligne ; en lignes à très grand texte | oui |
| BA-07 | Ouvrir la note d'une ligne ou d'une carte, avec retour par ← | oui |
| BA-08 | Modifier une cellule sur place : texte, nombre, refus avec message | oui |
| BA-09 | Cellule booléenne : bascule en un tap | oui |
| BA-10 | Cellule date : sélecteur du système | peut-être |
| BA-11 | Cellule liste : feuille pour ajouter et retirer des éléments | peut-être |
| BA-12 | Appui long sur une ligne ou une carte : feuille d'actions du fichier | oui |
| BA-14 | « Edit definition » : éditeur YAML plein écran | oui |
| BA-15 | Coloration du YAML | oui |
| BA-16 | Kanban sur téléphone : onglets de colonnes avec compteur, une colonne à la fois | oui |
| BA-17 | Kanban sur grand écran : colonnes côte à côte | oui |
| BA-18 | Déplacer une carte : appui long, puis glisser sur un onglet | oui |
| BA-19 | Déplacer une carte sans glisser : feuille « Move to… » avec les colonnes | oui |
| BA-20 | « New card » : champ de titre dans la colonne affichée, Retour crée | oui |
| BA-21 | Carte kanban avec les champs configurés dans la Base | peut-être |

## 1.7 Graphe (13)

| ID | Function | v1 |
|---|---|---|
| GR-01 | Graphe de force : couleurs par classe, taille selon les liens entrants | oui |
| GR-02 | Légende des classes | oui |
| GR-03 | Toucher un nœud ouvre sa note, avec retour par ← | oui |
| GR-04 | Un doigt sur un nœud : le déplacer | oui |
| GR-05 | Deux doigts : déplacer la vue et zoomer | oui |
| GR-06 | « Fit » : tout recadrer | oui |
| GR-07 | « Find » : chercher un nœud, la caméra vole jusqu'à lui | oui |
| GR-08 | Appui long : sélection qui garde les noms du nœud et de ses voisins | oui |
| GR-09 | Noms affichés selon le zoom, sans chevauchement | oui |
| GR-10 | « Edit definition » dans la barre du graphe | oui |
| GR-12 | Résumés affichés sous la légende | peut-être |

## 1.8 Réglages et thèmes (21)

| ID | Function | v1 |
|---|---|---|
| RG-01 | Ouvrir Réglages depuis la sidebar ; pages empilées, retour du système, pas de barre du bas | oui |
| RG-02 | « Open notes in » : Reading ou Editing | oui |
| RG-03 | Apparence : suivre le système (par défaut), forcer le clair, forcer le sombre. Confirmé par Luca le 2026-12-11, pour la tranche Réglages ; d'ici là, l'app suit le téléphone | oui |
| RG-04 | Galerie de thèmes : miniatures, un tap applique, un thème clair et un thème sombre | oui |
| RG-05 | Les 22 thèmes intégrés du desktop | oui |
| RG-06 | Importer un thème depuis un fichier JSON ; erreur en toast | oui |
| RG-07 | Retirer un thème importé | oui |
| RG-10 | Polices par variante : Interface, Reading, Headings, Code | oui |
| RG-11 | Cinq familles : Default, System sans, System serif, System monospace, Pixeloid Sans | oui |
| RG-12 | Liste complète des polices du système | peut-être |
| RG-13 | « Reset to theme defaults » | oui |
| RG-15 | Aperçu en direct des polices | peut-être |
| RG-16 | À propos : version, copiable | oui |
| RG-17 | Licences : la liste, puis le texte de chacune | oui |
| RG-18 | Liens Privacy policy, Terms of service, Release source | oui |

## 1.9 Partage et clip (9)

| ID | Function | v1 |
|---|---|---|
| PC-01 | Partager la note ouverte, par le bouton Share de la barre | oui |
| PC-02 | Partager l'image ouverte | oui |
| PC-03 | « Share… » dans la feuille d'actions d'un fichier | peut-être |
| PC-04 | Recevoir un texte ou une URL partagés : feuille « New note » avec son titre | oui |
| PC-05 | Clip : choisir le coffre et le dossier, créer un dossier, retenir le dernier | oui |
| PC-06 | Clip au format du Clipper desktop : lien, `source:`, `created:` | oui |
| PC-07 | Clip sans coffre où écrire : message et bouton « Open Datalith » | oui |
| PC-08 | Clip enregistré : confirmation, et « Open » sur Android | oui |

## 1.10 Liens (12)

| ID | Function | v1 |
|---|---|---|
| LI-01 | Toucher un wikilien ouvre sa cible | oui |
| LI-02 | Wikilien sans cible : aspect atténué, toast « Link target not found » | oui |
| LI-03 | Lien externe : ouvert dans le navigateur | oui |
| LI-04 | Appui long sur un lien : Open, Copy link | oui |
| LI-05 | Liens des propriétés, cliquables | oui |
| LI-06 | ← → toujours dans la barre, grisés quand ils ne mènent nulle part | oui |
| LI-07 | Seuls les liens suivis créent de l'historique, pas la sidebar ni la recherche | oui |
| LI-08 | Historique gardé après relance, avec le défilement, la vue de Base et la caméra du graphe | oui |
| LI-09 | Lien profond `datalith://open?vault=…&path=…` | oui |
| LI-10 | Lien profond en erreur : toast (coffre absent avec « Open folder… », fichier absent, lien invalide) | oui |
| LI-11 | Ouvrir, depuis une autre app, un fichier situé dans un coffre | peut-être |

## 1.11 Navigation et coque (13, domaine ajouté)

| ID | Function | v1 |
|---|---|---|
| NA-01 | Sidebar en tiroir : balayage à droite depuis le contenu ; balayage à gauche ou tap sur le voile pour fermer | oui |
| NA-02 | Grand écran : sidebar ancrée, bouton pour la masquer à côté de ← → | oui |
| NA-03 | Barre du bas selon le contenu : 5 éléments au plus, jamais de menu « ⋯ » | oui |
| NA-04 | Toasts : pile de 3 ; 5 s, ou 8 s avec une action ou une erreur ; balayer pour fermer | oui |
| NA-05 | Retour Android : feuille, recherche ou tiroir ; puis édition ; puis historique ; puis quitter | oui |
| NA-06 | iPhone Duo : fermé, livre, tabletop, ouvert | oui |
| NA-07 | iPad : Split View, Slide Over, Stage Manager | oui |
| NA-08 | Android pliable (livre, tabletop) et tablette | peut-être |
| NA-09 | Clavier physique : les raccourcis fixes du desktop, listés par le système | oui |
| NA-10 | Taille du texte de l'OS, jusqu'à la plus grande | oui |
| NA-11 | Indice de premier usage : « Swipe right for your files », trois fois | peut-être |
