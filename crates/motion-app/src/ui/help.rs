//! La fenêtre « ? » : les gestes du logiciel, et où retrouver ce qu'on connaît de Premiere Pro ou d'After Effects.

use crate::app::{App, Dialog};
use crate::keys::say;
use crate::theme::*;
use crate::ui::{power, update};
use eframe::egui::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Start,
    Premiere,
    After,
    Resolve,
}

const HINTS: [&str; 43] = [
    "« Shorts automatiques » accepte un culte entier : Hetsika sépare les chants, les paroles et la prédication.",
    "« Shorts automatiques », « Publier… » : une couverture et un texte prêts pour Facebook, TikTok et YouTube.",
    "« Shorts automatiques », « Régler… » : ton logo, ta couleur et ta phrase de fin sur chaque short.",
    "Glisse un élément sur l'image pour l'ajouter.",
    "Glisse une animation ou un effet sur un calque, dans l'image ou dans la timeline.",
    "Une seule timeline pour toute la vidéo : glisse un bloc où tu veux, tire ses bords, monte-le d'une piste pour qu'il passe devant.",
    "Plusieurs clips à la fois : tire un cadre autour d'eux dans le vide de la timeline, ou clique en tenant Maj. Ils se déplacent, se coupent et s'effacent ensemble.",
    "« Lier » (Ctrl+L) les garde toujours ensemble. « Fusionner » (Ctrl+G) en fait un seul bloc, avec ses propres effets : double-clique dessus pour l'ouvrir.",
    "« Format », en haut, refait la mise en page pour YouTube, TikTok ou un carré, et chaque format garde ses retouches. À l'export, coche ceux que tu veux : ils sortent tous d'un coup.",
    "Un lower third ou une intro qui te plaît : choisis ses calques, clic droit, « Garder comme modèle ». Il est là pour tous tes projets, et « Partager » le donne à ton équipe.",
    "« Montage automatique », sur l'accueil : dépose tes vidéos et ta musique, écris un titre. Hetsika coupe sur les temps, et tout se modifie ensuite dans la timeline.",
    "« Shorts automatiques », sur l'accueil : choisis une longue vidéo, une prédication par exemple. Hetsika propose ses passages les plus forts en vidéos verticales sous-titrées. Une IA en ligne peut aussi choisir, d'après le sens. Écoute-les avant de publier.",
    "« Titre dans le décor » : glisse cet effet sur un titre posé sur une vidéo. Il passe derrière les immeubles, les arbres ou une personne.",
    "Un clic sur un modèle dans la timeline choisit tous ses calques, et Suppr les enlève tous. Pour un seul, clique-le dans l'image, ou Alt+clic.",
    "Double-clique sur un texte pour l'écrire.",
    "Un mot souligné en rouge est peut-être mal écrit : clique sur le bon mot, sous le champ, ou sur « + » s'il est juste.",
    "Avant de publier : Exporter, puis « Vérifier d'abord ». Textes oubliés, son trop fort, image floue… « Voir » t'emmène au bon moment.",
    "Glisse une vidéo sur l'image, ou sur une photo pour la remplacer. Tire les bords de sa barre pour la couper.",
    "« Sous-titres automatiques » : le logiciel écoute la voix et écrit ce qu'elle dit. Clique sur un texte pour le corriger, tire les blocs de la timeline pour changer leur moment.",
    "« Corriger avec une IA… », sous les sous-titres : elle retrouve les mots mal entendus, et tu relis chaque correction avant de l'appliquer.",
    "« Paroles » : tout ce qui est dit s'écrit à gauche. Glisse sur une phrase, puis Suppr, et elle quitte la vidéo ; un clic sur un passage barré le remet. « Enlever les silences » les montre avant de les retirer.",
    "Clique sur la musique, puis « Quand quelqu'un parle », « Baisser ce son » : elle descend sous la voix, puis remonte. Un double-clic sur un son pose un point de volume, à tirer.",
    "« Améliorer la voix », sur un son ou une vidéo : le bruit et l'écho s'en vont, le volume devient égal. « Avant » et « Après » comparent pendant la lecture.",
    "Glisse une vidéo sur la ligne des sons, en bas : seul son son est gardé. « Séparer le son », d'un clic droit, garde les deux.",
    "Ralentis ou accélère une vidéo à droite. « Mouvement » la fait freiner sur l'action.",
    "« Supprimer le fond » détoure une photo ou une personne filmée. « Retoucher au pinceau » corrige la découpe ; dans une vidéo, ton trait suit le mouvement.",
    "« Étalonnage », en haut : toute la couleur, en grand. Choisis un style tout prêt, ou règle les roues et les courbes ; « Zones » n'agit que sur un visage, un ciel ou l'arrière-plan.",
    "« Enlever le grain » : une vidéo filmée avec peu de lumière devient nette, prête à étalonner. « Agrandir en qualité » : une photo ou une vidéo HD garde des contours nets en 4K.",
    "« Stabiliser » : une vidéo filmée à la main ne tremble plus. « Plan fixe » la pose comme sur un trépied.",
    "« Garder au centre » : une personne, ou ce que tu montres d'un clic, reste au milieu de l'écran. Une vidéo large posée en vertical suit alors son sujet.",
    "« Effacer au pinceau » : arrête la vidéo, peins une fois sur une ombre ou un objet, et il disparaît du début à la fin. Marche aussi sur une photo.",
    "Une liste se met en page toute seule : double-clique dessus, écris, Entrée pour la ligne suivante, ou colle un texte de plusieurs lignes. « Éléments » en a une à glisser sur ta vidéo.",
    "« 3 choses à savoir » et « Intro journal » : clique sur un point, et ajoute, retire ou range les autres à droite. Chacun a son écran.",
    "« Personnages » : clique sur quelqu'un, puis change sa peau, ses cheveux, sa tenue à droite. Place la tête de lecture et clique sur une action : il la fait à partir de là.",
    "Pour inventer un geste, tire les mains, les pieds ou la tête d'un personnage sur l'image, avance dans le temps, tire encore. « Garder dans “Mes actions” » le resservira.",
    "Glisse « Étiquette » sur un objet : le point le suit, relié à ton titre. « Suivre un objet » fait de même pour un texte, une photo ou un logo.",
    "« Ajouter une caméra », sous les pistes : elle avance, tourne ou glisse, et tes calques prennent de la profondeur. « Libre » : déplace-la toi-même sur l'image.",
    "Modèle « Rétrospective » : dépose toutes tes photos d'un coup, ou leur dossier. La caméra les traverse.",
    "Modèle « Affiches animées » : « Caler les mots sur ma voix » fait apparaître chaque mot quand tu le dis.",
    "Onglet « Sons » : clique pour écouter un bruitage, glisse-le sur un titre et il tombe quand le titre arrive. Il le suit partout.",
    "Tes propres sons : importe-les dans « Mes sons », ils y restent pour tous tes projets.",
    "Glisse une musique depuis l'Explorateur, puis « Caler sur le rythme » : les coupes et les calques tombent sur ses temps.",
    "Le losange à côté d'un réglage pose une image clé : change la valeur plus loin et le mouvement se crée.",
];

const KEYS: [(&str, &str); 17] = [
    ("Espace", "Lire ou mettre en pause"),
    ("Ctrl+Z  /  Ctrl+Y", "Annuler, rétablir"),
    ("Ctrl+C, Ctrl+V, Ctrl+D", "Copier, coller, dupliquer"),
    ("Suppr", "Supprimer ce qui est choisi"),
    ("Maj+clic, Ctrl+A", "Choisir plusieurs clips, tout choisir"),
    ("A", "Choisir tout ce qui suit le clic"),
    ("Ctrl+L", "Lier ou délier ce qui est choisi"),
    ("Ctrl+G  /  Ctrl+Maj+G", "Fusionner en un bloc, défusionner"),
    ("Alt+flèches", "Décaler les clips d'une image, ou d'une piste"),
    ("Ctrl+K", "Couper à la tête de lecture"),
    ("C, puis V", "Prendre la lame et cliquer pour couper, puis la ranger"),
    ("Q  /  W", "Rogner le début ou la fin jusqu'à la tête de lecture"),
    ("Flèches", "Déplacer d'un pixel (Maj : 10), ou image par image"),
    ("Maj pendant un geste", "Sans aimantation ; rotation par 15°"),
    ("Ctrl+molette", "Zoomer sur l'image ou la timeline"),
    ("+  /  −  /  \\", "Agrandir, réduire, voir toute la timeline"),
    ("Ctrl+S, Ctrl+I, Ctrl+M", "Enregistrer tout de suite (sinon, cela se fait tout seul), importer, exporter"),
];

/// Ce qu'on cherche, puis où c'est ici. Une ligne sans réponse est un titre.
type Row = (&'static str, &'static str);

const PREMIERE: &[Row] = &[
    ("Les mêmes touches", ""),
    ("Lame (C), Sélection (V)", "C et V. La lame est aussi au-dessus des pistes."),
    ("Ajouter un montage (Ctrl+K)", "Ctrl+K coupe ce qui est choisi à la tête de lecture. Ctrl+Maj+K coupe toutes les pistes."),
    ("Choisir plusieurs clips", "Un cadre tiré dans le vide de la timeline, Maj+clic pour ajouter ou retirer, Ctrl+A pour tout."),
    ("Sélection de piste en aval (A)", "A, puis un clic : tout ce qui suit est choisi. Avec Maj, une seule piste."),
    ("Lier, dissocier (Ctrl+L)", "Ctrl+L, ou un clic droit. Alt+clic choisit un seul des clips liés."),
    ("Copier en glissant (Alt)", "Tiens Alt et glisse : une copie part, l'original reste."),
    ("Décaler (Alt+flèches)", "Une image à gauche ou à droite, cinq avec Maj. En haut ou en bas : une piste."),
    ("Rogner (Q, W)", "Q rogne le début, W la fin. Tu peux aussi tirer les bords d'une barre."),
    ("J, K, L", "Recule d'une seconde, arrête, lit."),
    ("Haut, Bas", "Coupe précédente, coupe suivante."),
    ("+, −, \\ et Alt+molette", "Agrandir, réduire, voir toute la timeline."),
    ("Ctrl+I, Ctrl+M", "Importer, exporter."),
    ("Où c'est ici", ""),
    ("Séquence", "Une seule timeline, du début à la fin. La vidéo dure jusqu'à la fin du dernier clip."),
    ("Pistes V1, V2…", "Les mêmes. La plus haute passe devant ; un bloc va de l'une à l'autre en le glissant."),
    ("Imbriquer", "« Fusionner en un bloc », Ctrl+G ou clic droit. Double-clique sur le bloc pour l'ouvrir ; Échap en sort."),
    ("Pistes audio", "Tout en bas, communes à toute la vidéo."),
    ("Options d'effet", "Les réglages, à droite."),
    ("Chronomètre, images clés", "Le losange à côté de chaque réglage."),
    ("Transitions vidéo", "Onglet « Transitions » : glisse-la sur la coupe entre deux clips."),
    ("Vitesse/Durée, remappage temporel", "« Vitesse » et « Mouvement », dans les réglages de la vidéo."),
    ("Stabilisation de déformation", "L'effet « Stabiliser »."),
    ("Réduction du bruit vidéo", "L'effet « Enlever le grain »."),
    ("Recadrage automatique", "L'effet « Garder au centre »."),
    ("Audio essentiel : dialogue, réduire le bruit", "« Améliorer la voix », à droite, sur un son ou une vidéo."),
    ("Images clés de volume", "Double-clique sur un son pour poser un point, puis tire-le. Ou le losange à côté de « Volume »."),
    ("Atténuation automatique (ducking)", "Choisis la musique, puis « Quand quelqu'un parle », à droite."),
    ("Dissocier l'audio et la vidéo", "Clic droit sur la vidéo, « Séparer le son ». Lie-les ensuite si tu veux qu'ils restent ensemble."),
    ("Transcrire, créer des sous-titres", "Onglet « Sous-titres ». Leur piste est en haut de la timeline."),
    ("Montage basé sur le texte", "Onglet « Paroles ». Le texte retiré reste barré : un clic le remet."),
    ("Objets graphiques essentiels", "Onglets « Éléments » pour les titres, « Modèles » pour les modèles prêts."),
    ("Proxies, rendu de la séquence", "Tout seul. Le trait vert de la règle montre ce qui est prêt."),
    ("Couleur Lumetri", "« Étalonnage », en haut : bases, roues, courbes, couleur visée, styles et finition."),
    ("Calque d'effets", "« Calque d'étalonnage », dans « Éléments » : il agit sur tout ce qu'il recouvre."),
    ("Instruments Lumetri", "À droite de l'image, dans « Étalonnage »."),
    ("Accélération GPU (Mercury)", "« Calcul », en bas de cette fenêtre ou dans « Exporter » : carte graphique ou processeur."),
];

const AFTER: &[Row] = &[
    ("Les mêmes touches", ""),
    ("P, S, R, T", "Montrent Position, Échelle, Rotation et Opacité, à droite."),
    ("J, K", "Image clé précédente, suivante, sur le calque choisi."),
    ("Lissage de vitesse (F9)", "F9 sur une image clé. Les autres courbes sont dans « Image clé », à droite."),
    ("[  et  ]", "Amènent le début ou la fin du calque à la tête de lecture."),
    ("Alt+[  et  Alt+]", "Rognent le début ou la fin. Q et W font la même chose."),
    ("I, O", "Vont au début, à la fin du calque."),
    ("Scinder le calque (Ctrl+Maj+D)", "La même chose, ou Ctrl+K."),
    ("Ctrl+[  et  Ctrl+]", "Reculent ou avancent le calque. Avec Maj, tout au bout."),
    ("Précomposer (Ctrl+Maj+C)", "La même chose, ou Ctrl+G. Double-clique sur le bloc pour l'ouvrir ; Échap en sort."),
    ("Page préc., Page suiv.", "Image par image. Avec Maj, dix par dix."),
    ("Entrée", "Renomme le calque."),
    ("Où c'est ici", ""),
    ("Composition", "Toute la vidéo, sur une seule timeline : des clips sur des pistes, rien d'autre."),
    ("Chronomètre", "Le losange à côté de chaque réglage. Les images clés se glissent sur la barre du calque."),
    ("Effets et paramètres prédéfinis", "Onglets « Animer » et « Effets » : glisse sur un calque."),
    ("Animateurs de texte", "Une entrée réglée sur « Par : Lettres » ou « Mots »."),
    ("Suivi de mouvement, objet parent", "« Suivre un objet », ou l'élément « Étiquette »."),
    ("Stabilisation de déformation VFX", "L'effet « Stabiliser »."),
    ("Supprimer le grain", "L'effet « Enlever le grain »."),
    ("Agrandissement avec maintien des détails", "L'effet « Agrandir en qualité »."),
    ("Remplissage d'après le contenu, tampon", "L'effet « Effacer au pinceau » : un seul coup de pinceau."),
    ("Pinceau Roto", "« Supprimer le fond », puis « Retoucher au pinceau »."),
    ("Calque 3D", "« Bascule 3D » et « Pivot 3D ». Devant une caméra, chaque calque a sa « Profondeur »."),
    ("Caméra, outils caméra (C)", "« Ajouter une caméra », sous les pistes. C passe de Glisser à Tourner et Avancer."),
    ("Profondeur de champ, changement de point", "« Mise au point », dans les réglages de la caméra."),
    ("Objet nul lié à la caméra", "Un des sept mouvements tout prêts, ou « Libre » avec des images clés."),
    ("Flou de mouvement", "L'effet « Flou de vitesse »."),
    ("Modes de fusion", "« Fusion », dans « Position »."),
    ("Aperçu", "Espace. Le trait vert de la règle montre ce qui est prêt."),
    ("Couleur Lumetri, courbes", "« Étalonnage », en haut."),
    ("Calque d'effets", "« Calque d'étalonnage », dans « Éléments » : il agit sur tout ce qu'il recouvre."),
    ("Expressions", "Il n'y en a pas ici. « Boucle » remplace les plus courantes."),
];

const RESOLVE: &[Row] = &[
    ("Où c'est ici", ""),
    ("Page Étalonnage", "« Étalonnage », en haut. « Montage » ramène à la timeline."),
    ("Nœuds en série", "La liste des corrections, à gauche : elles s'appliquent de haut en bas. L'œil coupe celle que tu veux."),
    ("Lift, Gamma, Gain, Offset", "Les quatre roues : Ombres, Tons moyens, Hautes lumières, Ensemble."),
    ("Courbes personnalisées", "« Courbes » : lumière, rouge, vert et bleu."),
    ("Teinte vs teinte, saturation, luminance", "Les trois dernières courbes : elles ne changent qu'une couleur."),
    ("Sélecteur (qualifier HSL)", "« Couleur visée » : la pipette, puis « Ajouter une nuance ». « Voir ce qui est choisi » montre la sélection."),
    ("Power Windows", "« Zones » : rond, rectangle, dégradé ou tracé libre, posés sur l'image."),
    ("Tracker", "« Suivre ce qu'il y a dessous », sur une forme."),
    ("Magic Mask", "« Zones », puis « Sujet », « Arrière-plan » ou « Pinceau »."),
    ("Scopes", "À droite : onde, parade, vecteurs, histogramme."),
    ("LUT", "« Styles » : importe un pack de fichiers .cube, il reste dans « Mes styles ». Ou enregistre le tien."),
    ("Galerie, plans fixes", "« Copier » et « Coller », à gauche, ou Ctrl+C et Ctrl+V d'un clip à l'autre."),
    ("Shot Match", "« Assortir à… », à gauche, puis le clip à imiter."),
    ("Désactiver l'étalonnage", "« Voir l'image d'avant »."),
    ("Timeline node, calque d'étalonnage", "« Calque d'étalonnage », dans « Éléments »."),
    ("Ce qui n'y est pas", ""),
    ("HDR, RAW, nœuds en parallèle", "L'export est en couleurs ordinaires, celles de YouTube et des téléphones."),
];

pub fn show(app: &mut App, ctx: &Context) {
    let r = Modal::new(Id::unique("aide")).frame(modal()).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.label(strong("Comment ça marche", 18.0));
        let pages = [(Page::Start, "Prise en main"), (Page::Premiere, "Premiere Pro"), (Page::After, "After Effects"), (Page::Resolve, "DaVinci Resolve")];
        segmented(ui, &mut app.help, &pages);
        ui.add_space(4.0);
        // Un petit écran de portable ne montre pas tout : le reste défile, et le bouton reste visible.
        let tall = (ctx.content_rect().height() - 240.0).min(560.0);
        ScrollArea::vertical().id_salt(app.help as u8).min_scrolled_height(tall).max_height(tall).show(ui, |ui| match app.help {
            Page::Start => {
                for s in HINTS {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new("•").color(LIME));
                        ui.add(Label::new(tight(s)).wrap());
                    });
                }
                ui.separator();
                table(ui, &KEYS);
            }
            Page::Premiere => table(ui, PREMIERE),
            Page::After => table(ui, AFTER),
            Page::Resolve => table(ui, RESOLVE),
        });
        ui.separator();
        update::row(app, ui);
        power::row(app, ui);
        ui.add_space(6.0);
        ui.button("Fermer").clicked()
    });
    if r.inner || r.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.dialog = Dialog::None;
    }
}

/// Avec les touches de cet ordinateur. Un guillemet ou un point-virgule ne commence jamais une ligne.
fn tight(s: &str) -> String {
    say(s).replace("« ", "«\u{a0}").replace(" »", "\u{a0}»").replace(" :", "\u{a0}:").replace(" ;", "\u{a0};")
}

fn table(ui: &mut Ui, rows: &[Row]) {
    for (what, here) in rows {
        if here.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(*what).color(LIME).size(13.0));
            continue;
        }
        ui.horizontal_top(|ui| {
            let left = 214.0;
            ui.allocate_ui_with_layout(vec2(left, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ui.add(Label::new(strong(tight(what), 12.5)).wrap());
            });
            ui.add(Label::new(weak(tight(here))).wrap());
        });
    }
}
