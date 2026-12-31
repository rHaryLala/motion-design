# Hetsika

Logiciel de motion design écrit en Rust, pour Windows et Mac, avec export 4K. Tout se calcule sur l'ordinateur, sans connexion ; Internet ne sert qu'à chercher une mise à jour. On part d'un modèle, on glisse des effets et des animations sur les calques, on exporte.

## Utiliser

1. Choisis un format (9:16, 16:9 ou 1:1), puis un modèle.
2. Écris tes textes dans le panneau de droite et clique sur une photo pour mettre la tienne. « Supprimer le fond » détoure ta photo.
3. Glisse ce que tu veux depuis la gauche :
   - une animation ou un effet sur un calque, dans l'image ou dans la timeline ;
   - un titre, une forme, un objet sur l'image ;
   - un modèle entre deux scènes ;
   - un bruitage sur un titre, une photo ou le passage entre deux scènes.
   Les modèles sont rangés par famille : Université Zurcher, À poser sur ta vidéo, Intros de logo, Hooks, Histoires, Affiches, Titres et News. Ceux des cinq premières arrivent avec leurs bruitages. Les effets « Polaroid », « Photo déchirée » et « Surligneur » s'appliquent aussi à tes propres photos, vidéos et textes ; dans un cadre, une photo se recadre sans se déformer. « Rétrospective » fait avancer la caméra dans un nuage de photos, puis l'année tourne. La transition « Mosaïque », l'animation « Flash blanc » et le décor « Carreaux de lumière » font arriver les images par carreaux.
   **À poser sur ta vidéo** : sept modèles sobres pour une vidéo où quelqu'un parle. Place la tête de lecture, puis clique sur le modèle ou glisse-le sur l'image : la vidéo et la voix continuent dessous, la durée ne change pas, et une caméra 3D fait glisser les textes devant.
   **La couleur du modèle** : rien de sélectionné, clique à droite sur une pastille de « Couleur du modèle ». Toute la vidéo change, photos teintées comprises ; les noirs, les gris et le logo gardent leurs couleurs.
   **Mes modèles** : choisis des calques dans la timeline, puis clic droit et **Garder comme modèle…**. Il reste en haut de l'onglet « Modèles » et sur l'accueil, pour tous tes projets, avec ses photos, ses animations et ses bruitages. Sans rien choisir, tout le montage est gardé. **Partager…** en fait un seul fichier, que l'autre personne dépose dans son Hetsika.
   **Les intros de logo** (en relief, dessiné, cinéma, rapide) s'ouvrent avec le logo de l'université. Remplace-le par une autre image : il change dans toutes les scènes, perd son fond blanc et prend la même place. Sur un décor sombre, ses parties noires passent en blanc.
   **Les bandeaux de nom** sont dans « Éléments » : glisse-en un sur une vidéo, écris le nom et la fonction. Il s'adapte au texte, entre et repart tout seul.
4. **Une seule timeline** pour toute la vidéo, avec des pistes V1, V2… : un bloc se glisse n'importe où, d'une piste à l'autre, et se rogne par ses bords. La ligne « Fond » montre les scènes, leur durée et leurs transitions. Celles de l'onglet **Transitions** se glissent entre deux scènes, ou sur une coupe. Plusieurs clips se choisissent d'un cadre ou avec Maj+clic, puis se glissent, se coupent, se copient, se **lient** (Ctrl+L) ou se **fusionnent** en un bloc (Ctrl+G) qu'un double-clic ouvre.
5. Ajoute tes vidéos : clique sur **Vidéo**, ou glisse un fichier MP4, MOV ou MKV (H.264 ou H.265) sur l'image. Lâchée sur une photo, la vidéo la remplace. Ses bords se tirent dans la timeline ; à droite, on choisit le passage montré, la vitesse, le volume, la boucle, et on adapte la scène à sa durée. Le projet retient où est le fichier, sans le copier.
6. Ralentis ou accélère une vidéo, de 0,1× à 10× : boutons et curseur à droite, ou effets « Ralenti » et « Accéléré » à glisser dessus. Le son suit sans changer la voix. **Ctrl+K** coupe la vidéo en deux, et chaque morceau a sa vitesse.
   Pour que la vitesse change pendant la lecture, choisis un mouvement : « Ralenti sur l'action », « Départ lent », « Arrivée lente » ou « À-coups ». Tire le repère sur le moment à montrer au ralenti, puis dose la force.
7. Supprime le fond d'une photo ou d'une vidéo : effet à glisser, ou **Fond** à droite. Une photo se détoure en quelques secondes (personnes, animaux, objets) ; dans une vidéo, seules les personnes sont reconnues. **Retoucher au pinceau** corrige la découpe ; dans une vidéo, le trait suit ce qu'il couvre. **Couleur unie** enlève un fond vert, bleu ou blanc.
8. Calme une vidéo filmée à la main : effet **Stabiliser**. **Force** règle la douceur du mouvement, **Plan fixe** pose la caméra comme sur un trépied. L'image est agrandie juste assez pour que ses bords ne se voient jamais.
9. Garde un sujet au milieu de l'écran : effet **Garder au centre**. Une vidéo large posée en 9:16 remplit l'écran et suit la personne filmée. Pour un animal, une voiture ou un ballon, **Choisir le sujet…** puis un clic sur un détail net ; **Corriger ici…** si le suivi se décale.
10. Efface l'ombre d'un drone, un micro, un logo ou une date : effet **Effacer au pinceau**. Arrête la vidéo, peins une fois dessus, et ça disparaît du début à la fin : l'ombre est éclaircie, l'objet est remplacé par ce qu'il cachait ou par le décor autour. **Protéger** met à l'abri ce qui est juste à côté. Marche aussi sur une photo.
11. Colle un titre à un objet qui bouge : glisse **Étiquette** sur cet objet, dans une vidéo ou une photo. Le point le suit, relié au titre par un trait. Un texte, une photo ou un logo suit aussi un objet : **Suivre un objet**, à droite. Si l'objet se cache, le calque s'efface ; s'il se décale, remets le point dessus.
12. Traverse tes photos : prends le modèle **Rétrospective**, puis dépose toutes tes photos et tes vidéos d'un coup, ou leur dossier. Elles prennent la place des exemples et se rangent seules ; la caméra les rencontre l'une après l'autre. À droite, **Traversée** règle l'avancée et **Profondeur** le moment où la caméra atteint une carte. **Compteur** fait tourner une année ou un nombre.
13. Fais parler tes affiches : prends **Affiches animées** ou **Affiches Zurcher**, clique sur une image pour mettre ta photo (elle se détoure toute seule), puis **Caler les mots sur ma voix**. Importe ton enregistrement : le logiciel écrit la phrase, une ligne par scène, et place chaque mot au moment où il est dit. Pour une langue qu'il ne connaît pas, écris la phrase et appuie sur Espace à chaque mot. Une couleur changée dans « Couleurs du projet » change partout.
14. Pose des bruitages depuis l'onglet **Sons** : clique pour écouter, glisse pour poser. Sur un titre, le bruitage tombe pile quand le titre arrive (ou part, au bout de sa barre), puis il le suit quand tu le déplaces, le copies ou le supprimes. Sur la ligne du bas, il se place librement. Volume, décalage et remplacement sont à droite.
   **Mes sons** garde tes propres fichiers d'un projet à l'autre : importe-les, ou glisse un dossier entier de l'Explorateur sur le panneau. Leur moment fort est trouvé tout seul.
15. Ajoute une musique en bas de la timeline : clique, ou glisse un fichier MP3, WAV, M4A, OGG, FLAC ou AIFF depuis l'Explorateur. Le son joue sur toute la vidéo ; volume, fondus et boucle se règlent à droite. Un double-clic sur le son pose une **image clé de volume**, à tirer. **Quand quelqu'un parle → Baisser ce son** fait descendre la musique sous la voix, et la baisse suit la voix qu'on déplace.
16. Choisis la musique, puis **Caler sur le rythme** : les scènes et l'arrivée des calques vont sur le temps le plus proche. Un titre qui porte un bruitage frappe sur le temps. Les temps sont marqués sur l'onde et aimantent ce que tu glisses ; Maj libère. Si le tempo est faux, double-le, divise-le par deux ou tape-le en rythme.
17. Clique sur **Sous-titres automatiques**, en haut de la timeline : le logiciel écoute la voix d'une vidéo ou d'un son et écrit ce qu'elle dit, en français ou en anglais, sans Internet. Chaque sous-titre est un bloc de la timeline à tirer, glisser, couper ou fusionner ; les textes se corrigent dans l'onglet **Sous-titres**, sans changer le moment des mots. Six styles, pour tous ou pour un seul ; dans **Mots empilés**, fait pour les vidéos verticales, un clic choisit le mot fort. Les sous-titres suivent la vidéo quand elle est déplacée, coupée ou ralentie. Relis avant de publier : les noms propres, le bruit et les voix qui se mêlent donnent des erreurs.
18. **Couper par le texte** : l'onglet **Paroles** écrit tout ce que dit une voix. Efface une phrase, et elle quitte la vidéo : l'image, le son et les sous-titres se rapprochent, une musique ou un titre raccourcit sans être coupé. Le texte retiré reste barré, et un clic le remet. **Enlever les silences** montre d'abord ceux qui vont partir.
19. **Améliorer la voix**, sur un son ou une vidéo : bruit de fond, écho, clarté, sifflantes et volume égal, avec « Avant / Après » pour comparer pendant la lecture. Tout se calcule hors ligne, sur une copie : le fichier d'origine reste intact.
20. Prends seulement le son d'une vidéo : glisse-la sur la ligne des sons, en bas de la timeline. **Séparer le son** (clic droit) garde la vidéo et met son son à part.
21. **Exporter** : MP4 avec le son jusqu'en 4K, de 24 à 60 images par seconde, ou images PNG accompagnées d'un `son.wav`.
    Coche un ou plusieurs formats (16:9, 9:16, 1:1) : chacun garde sa propre mise en page, et ils sont exportés l'un après l'autre. **Vérifier d'abord** les regarde tous et montre ce qui mérite un dernier regard : texte trop petit ou caché par les boutons de TikTok, son trop fort, image floue.

Pour un mouvement libre, active « Enregistrer un mouvement », avance dans le temps, puis déplace le calque. Le bouton « ? » rappelle les gestes et les raccourcis.

## Mises à jour

Le logiciel cherche seul une nouvelle version, la télécharge pendant qu'on travaille et propose « Redémarrer pour mettre à jour ». Seul ce qui change est transporté : les données de la voix et du détourage sont reprises dans le programme en place. Rien n'est envoyé.

Pour publier une version : augmenter `version` dans `Cargo.toml` et écrire ses nouveautés sous le même numéro dans `NOUVEAUTES.md`. Dès que ce changement arrive sur la branche principale, `.github/workflows/publier.yml` passe tous les essais, fabrique les programmes Mac et Windows, puis publie la version tout seul. Si un essai échoue, rien ne sort. Un numéro déjà publié ne ressort jamais. Créer soi-même la version `v` + numéro sur GitHub marche aussi.

## Venir de Premiere Pro ou d'After Effects

Les touches des deux logiciels marchent en même temps : C et V (lame, sélection), Ctrl+K ou Ctrl+Maj+D (couper), Q et W ou Alt+[ et Alt+] (rogner), J K L, Haut et Bas (coupes), Page préc. et Page suiv. (images), P S R T (montrer un réglage), F9 (adoucir une image clé), [ et ] (amener un calque à la tête de lecture), Ctrl+[ et Ctrl+] (ordre des calques), Ctrl+L (lier), A (tout ce qui suit), Alt+flèches (décaler), Ctrl+G ou Ctrl+Maj+C (fusionner), Ctrl+I, Ctrl+M. Le bouton « ? » a une page pour chacun : ce qu'on cherche, et où c'est ici.

Les vidéos en VP9 ou AV1, comme celles de YouTube, ne se lisent pas.

## Compiler

Sous Windows, avec [Rust](https://rustup.rs) et les outils C++ de Visual Studio :

```
cargo build --release -p motion-app
```

Le programme se trouve ensuite dans `target\release\Hetsika.exe`. Il n'a besoin d'aucun autre fichier.

Depuis Linux, `tools/windows.sh` fabrique le même programme et son installateur (`tools/installateur.nsi`) dans `dist/`. Sur un Mac, `tools/mac.sh` fabrique l'application pour les puces Apple et Intel ; GitHub le fait et l'essaie tout seul à chaque changement (`.github/workflows/mac.yml`). Pour compiler sous Linux, il faut `libasound2-dev` ; pour l'exécuter, `libxkbcommon-x11`.

Les tests se lancent avec `cargo test`.

## Organisation

- `crates/motion-core` : modèle, animations, rendu, modèles prêts à l'emploi, export. Aucune dépendance à l'interface.
- `crates/motion-voice` : le réseau qui écoute la voix, en morceaux compressés.
- `crates/motion-app` : l'application. L'aperçu et l'export passent par le même rendu et le même mélange du son.
- `crates/motion-update` : la recherche, le téléchargement et la mise en place des mises à jour. `tools/site.py` permet de les essayer sans rien publier.
- `docs/superpowers` : conception et plan.

## Ressources embarquées

Les licences des composants vidéo et son sont dans `LICENCES.txt`, à joindre à toute copie du programme. Les polices sont sous licence SIL Open Font License, jointe dans `crates/motion-core/assets/fonts`. Les contours des terres viennent de Natural Earth (domaine public). Les deux réseaux de détourage, dans `crates/motion-core/models`, viennent de BiRefNet et de MODNet ; `tools/modeles.py` les prépare. Le réseau qui écoute la voix est Parakeet TDT 0.6b v3 de NVIDIA, réentraîné par moondream et exporté par Olicorne (CC BY 4.0) ; `tools/voix.py` le réduit. Les objets (micro, fusée, trophée…) sont générés par `tools/objects.py`, et les photos des baobabs et des rizières sont dans le domaine public (détail dans `LICENCES.txt`). Les photos du campus et des étudiants ont été fournies pour ce projet : elles restent à leurs auteurs et ne sont pas libres de réutilisation. Le logo de l'Université Adventiste Zurcher appartient à l'université. Les bruitages viennent du SFX Kit de Wyzowl (CC0 1.0), rangé par `tools/bruitages.py`, et de bank-sfx (CC0 1.0), dont `tools/bruitages_riches.py` se sert pour enrichir les passages et les impacts ; celui du feu est calculé pour Hetsika.
