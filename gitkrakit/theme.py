"""
theme.py
Couleurs et feuille de style de l'application, centralisées pour que
tous les widgets (fenêtre, graphe, panneaux) partagent la même palette.
"""
from __future__ import annotations

import os
import zlib
from pathlib import Path

from PySide6.QtCore import QSettings, Qt
from PySide6.QtGui import QColor, QFont, QFontDatabase, QPalette

RESOURCES_DIR = Path(__file__).resolve().parent / "resources"
FONTS_DIR = RESOURCES_DIR / "fonts"
_bundled_fonts_loaded = False

THEME_SYSTEM = "system"
THEME_LIGHT = "light"
THEME_DARK = "dark"
THEME_MODES = (THEME_SYSTEM, THEME_LIGHT, THEME_DARK)

UI_FONT_FAMILY = "Segoe UI"
MONO_FONT_FAMILY = "Consolas"


def _load_bundled_fonts() -> None:
    """Register the fonts shipped in resources/fonts (once per process)."""
    global _bundled_fonts_loaded
    if _bundled_fonts_loaded:
        return
    _bundled_fonts_loaded = True
    for font_file in sorted(FONTS_DIR.glob("*.ttf")):
        QFontDatabase.addApplicationFont(str(font_file))


def configure_fonts(app) -> None:
    """Select modern installed fonts while retaining cross-platform fallbacks."""
    global UI_FONT_FAMILY, MONO_FONT_FAMILY
    _load_bundled_fonts()
    available = set(QFontDatabase.families())

    ui_candidates = (
        "Inter",
        "Bahnschrift",
        "Segoe UI Variable Text",
        "Segoe UI",
        "SF Pro Text",
        "Noto Sans",
        "Ubuntu",
    )
    mono_candidates = (
        "Cascadia Mono",
        "Cascadia Code",
        "JetBrains Mono",
        "Consolas",
        "DejaVu Sans Mono",
    )
    UI_FONT_FAMILY = next(
        (family for family in ui_candidates if family in available),
        app.font().family(),
    )
    MONO_FONT_FAMILY = next(
        (family for family in mono_candidates if family in available),
        "monospace",
    )

    ui_font = QFont(UI_FONT_FAMILY)
    ui_font.setPointSizeF(10.0)
    ui_font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)
    ui_font.setHintingPreference(QFont.HintingPreference.PreferVerticalHinting)
    app.setFont(ui_font)

# Palettes inspirées de Notion : fonds chauds et neutres, séparateurs à
# peine visibles, un seul bleu d'accent et les teintes de tags de Notion
# (vert, bleu, orange, rose, violet, jaune, marron, rouge) pour les
# statuts de fichiers et les branches du graphe.
_DARK = {
    "colors": (
        # BACKGROUND, PANEL_BG, SURFACE, BORDER, TEXT,
        "#191919", "#202020", "#2c2c2c", "#2f2f2f", "#d4d4d4",
        # TEXT_MUTED, HIGHLIGHT, ACCENT, ACCENT_DIM, ACCENT_SOFT
        "#9b9b9b", "#ffffff", "#2383e2", "#0077d4", "#1b2e41",
    ),
    "extra": {"elevated": "#252525", "input": "#252525", "scroll": "#474747"},
    "status": {
        "modified": "#ca9849", "added": "#529e72", "deleted": "#df5452",
        "renamed": "#379ad3", "copied": "#379ad3", "untracked": "#9b9b9b",
        "conflict": "#c77d48", "typechange": "#ca9849",
    },
    "lanes": ["#529e72", "#379ad3", "#c77d48", "#d15796", "#9d68d3", "#ca9849", "#ba856f", "#df5452"],
}

_LIGHT = {
    "colors": (
        "#ffffff", "#f7f7f5", "#ececeb", "#e9e9e7", "#37352f",
        "#787774", "#ffffff", "#2383e2", "#0077d4", "#e0eefb",
    ),
    "extra": {"elevated": "#ffffff", "input": "#f7f6f3", "scroll": "#d3d1cb"},
    "status": {
        "modified": "#cb912f", "added": "#448361", "deleted": "#d44c47",
        "renamed": "#337ea9", "copied": "#337ea9", "untracked": "#787774",
        "conflict": "#d9730d", "typechange": "#cb912f",
    },
    "lanes": ["#448361", "#337ea9", "#d9730d", "#c14c8a", "#9065b0", "#cb912f", "#9f6b53", "#d44c47"],
}

STATUS_COLORS: dict[str, str] = {}
LANE_COLORS: list[str] = []
CURRENT_EFFECTIVE_MODE = THEME_DARK

# Teintes des instances secondaires, choisies loin du bleu de l'instance principale.
INSTANCE_TINT_HUES = (28, 145, 280, 330, 172, 50)
_SURFACE_TINT_RATIOS = (0.08, 0.08, 0.10, 0.14)  # BACKGROUND, PANEL_BG, SURFACE, BORDER
_instance_hue: int | None = None


def set_instance_hue(hue: int | None) -> None:
    """Teinte la palette (None pour revenir aux couleurs d'origine)."""
    global _instance_hue
    _instance_hue = None if hue is None else hue % 360


def hue_for_path(path: str) -> int:
    """Teinte stable pour un dépôt : le même chemin donne toujours la même couleur."""
    key = os.path.normcase(os.path.abspath(path))
    return INSTANCE_TINT_HUES[zlib.crc32(key.encode("utf-8")) % len(INSTANCE_TINT_HUES)]


def _blend(color: str, tint: QColor, ratio: float) -> str:
    base = QColor(color)
    mixed = QColor(
        round(base.red() + (tint.red() - base.red()) * ratio),
        round(base.green() + (tint.green() - base.green()) * ratio),
        round(base.blue() + (tint.blue() - base.blue()) * ratio),
    )
    return mixed.name()


def _with_hue(color: str, hue: int) -> str:
    base = QColor(color)
    h, s, l, _alpha = base.getHsl()
    return QColor.fromHsl(hue, s, l).name()


def _tinted(palette: dict, hue: int) -> dict:
    colors = list(palette["colors"])
    tint = QColor.fromHsl(hue, 180, 130)
    for index, ratio in enumerate(_SURFACE_TINT_RATIOS):
        colors[index] = _blend(colors[index], tint, ratio)
    for index in (7, 8, 9):  # ACCENT, ACCENT_DIM, ACCENT_SOFT
        colors[index] = _with_hue(colors[index], hue)
    return {**palette, "colors": tuple(colors)}


def _set_palette(palette: dict, effective_mode: str) -> None:
    global BACKGROUND, PANEL_BG, SURFACE, BORDER, TEXT, TEXT_MUTED
    global HIGHLIGHT, ACCENT, ACCENT_DIM, ACCENT_SOFT, CURRENT_EFFECTIVE_MODE
    global ELEVATED, INPUT_BG, SCROLL_THUMB
    (
        BACKGROUND, PANEL_BG, SURFACE, BORDER, TEXT, TEXT_MUTED,
        HIGHLIGHT, ACCENT, ACCENT_DIM, ACCENT_SOFT,
    ) = palette["colors"]
    ELEVATED = palette["extra"]["elevated"]
    INPUT_BG = palette["extra"]["input"]
    SCROLL_THUMB = palette["extra"]["scroll"]
    STATUS_COLORS.clear()
    STATUS_COLORS.update(palette["status"])
    LANE_COLORS[:] = palette["lanes"]
    CURRENT_EFFECTIVE_MODE = effective_mode


_set_palette(_DARK, THEME_DARK)


def saved_theme_mode() -> str:
    mode = str(QSettings("GitKrakit", "GitKrakit").value("appearance/theme", THEME_SYSTEM))
    return mode if mode in THEME_MODES else THEME_SYSTEM


def save_theme_mode(mode: str) -> None:
    if mode in THEME_MODES:
        QSettings("GitKrakit", "GitKrakit").setValue("appearance/theme", mode)


def system_uses_dark_mode(app) -> bool:
    try:
        scheme = app.styleHints().colorScheme()
        if scheme == Qt.ColorScheme.Dark:
            return True
        if scheme == Qt.ColorScheme.Light:
            return False
    except (AttributeError, RuntimeError):
        pass
    return app.palette().color(QPalette.Window).lightness() < 128


def resolve_theme_mode(mode: str, system_dark: bool) -> str:
    requested = mode if mode in THEME_MODES else THEME_SYSTEM
    if requested == THEME_SYSTEM:
        return THEME_DARK if system_dark else THEME_LIGHT
    return requested


def build_stylesheet() -> str:
    """Feuille de style « Notion-like » : surfaces plates, aucune ombre,
    séparateurs d'un pixel, survols en gris chaud et un seul bleu d'accent."""
    return f"""
QWidget {{
    background-color: {BACKGROUND};
    color: {TEXT};
    font-family: "{UI_FONT_FAMILY}", sans-serif;
    font-size: 10pt;
}}

/* ---- listes / arbres : lignes plates, survol gris, sélection bleu pâle ---- */
QListWidget, QTreeWidget {{
    background-color: transparent;
    border: none;
    padding: 0;
    outline: none;
}}
QListWidget::item, QTreeWidget::item {{
    color: {TEXT};
    padding: 4px 6px;
    border-radius: 4px;
}}
QListWidget::item:hover, QTreeWidget::item:hover {{
    background-color: {SURFACE};
}}
QListWidget::item:selected, QTreeWidget::item:selected {{
    background-color: {ACCENT_SOFT};
    color: {TEXT};
}}

/* ---- barre latérale ---- */
QWidget#sidebarPanel, QWidget#sidebarSection, QWidget#sidebarGroupHeader {{
    background-color: {PANEL_BG};
    border: none;
}}
QTreeWidget#sidebarTree {{
    background-color: {PANEL_BG};
    border: none;
    padding: 0 6px 8px 4px;
}}
QTreeWidget#sidebarTree::item {{
    color: {TEXT};
    min-height: 24px;
    padding: 1px 4px;
    margin: 0;
    border: none;
    border-radius: 4px;
}}
QTreeWidget#sidebarTree::item:hover {{
    background-color: {SURFACE};
}}
QTreeWidget#sidebarTree::item:selected {{
    background-color: {SURFACE};
    color: {TEXT};
}}
QLineEdit#sidebarFilter {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 5px 8px;
    color: {TEXT};
}}
QLineEdit#sidebarFilter:hover {{
    background-color: {SURFACE};
}}
QLineEdit#sidebarFilter:focus {{
    background-color: {INPUT_BG};
    border-color: {ACCENT};
}}

/* ---- titres de section (petit, gris, semi-gras) ---- */
QLabel#sectionTitle {{
    color: {TEXT_MUTED};
    font-size: 8.5pt;
    font-weight: 600;
    background: transparent;
    padding: 0 2px;
}}

/* ---- champs de saisie ---- */
QTextEdit, QPlainTextEdit {{
    background-color: {INPUT_BG};
    border: 1px solid {BORDER};
    border-radius: 4px;
    padding: 6px;
    font-family: "{MONO_FONT_FAMILY}", monospace;
    selection-background-color: {ACCENT_SOFT};
    selection-color: {TEXT};
}}
QTextEdit:focus, QPlainTextEdit:focus {{
    border-color: {ACCENT};
}}
QLineEdit {{
    background-color: {INPUT_BG};
    border: 1px solid {BORDER};
    border-radius: 4px;
    padding: 5px 8px;
    font-family: "{UI_FONT_FAMILY}", sans-serif;
    selection-background-color: {ACCENT_SOFT};
    selection-color: {TEXT};
}}
QLineEdit:focus {{
    border-color: {ACCENT};
}}
QComboBox {{
    background-color: transparent;
    border: 1px solid {BORDER};
    border-radius: 4px;
    padding: 5px 8px;
}}
QComboBox:hover {{ background-color: {SURFACE}; }}
QComboBox:focus {{ border-color: {ACCENT}; }}
QComboBox::drop-down {{ border: none; width: 20px; }}
QComboBox QAbstractItemView {{
    background-color: {ELEVATED};
    border: 1px solid {BORDER};
    border-radius: 6px;
    padding: 4px;
    outline: none;
    selection-background-color: {SURFACE};
    selection-color: {TEXT};
}}

/* ---- boutons : fantômes par défaut, bleu plein pour l'action principale ---- */
QPushButton {{
    color: {TEXT};
    background-color: transparent;
    border: 1px solid {BORDER};
    padding: 6px 12px;
    border-radius: 4px;
}}
QPushButton:hover {{
    background-color: {SURFACE};
}}
QPushButton:pressed {{
    background-color: {BORDER};
}}
QPushButton:focus, QToolButton:focus {{
    border-color: {ACCENT};
}}
QPushButton:disabled, QToolButton:disabled {{
    color: {TEXT_MUTED};
    background-color: transparent;
    border-color: {BORDER};
}}
QPushButton#primaryButton {{
    color: #ffffff;
    background-color: {ACCENT};
    border: 1px solid {ACCENT};
    font-weight: 600;
}}
QPushButton#primaryButton:hover {{
    background-color: {ACCENT_DIM};
    border-color: {ACCENT_DIM};
}}
QPushButton#primaryButton:disabled {{
    color: {TEXT_MUTED};
    background-color: {SURFACE};
    border-color: {SURFACE};
}}
QPushButton#compactButton, QPushButton#ghostButton {{
    color: {TEXT_MUTED};
    background-color: transparent;
    border-color: transparent;
    padding: 3px 6px;
    font-size: 8.5pt;
}}
QPushButton#ghostButton {{
    font-size: 10pt;
    padding: 5px 8px;
}}
QPushButton#compactButton:hover, QPushButton#ghostButton:hover {{
    color: {TEXT};
    background-color: {SURFACE};
}}
QPushButton#compactButton:disabled, QPushButton#ghostButton:disabled {{
    color: {TEXT_MUTED};
    background-color: transparent;
    border-color: transparent;
}}
QToolButton {{
    color: {TEXT};
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 4px 8px;
}}
QToolButton:hover {{
    background-color: {SURFACE};
}}

/* ---- barre d'outils : en-tête de page plat ---- */
QToolBar {{
    background-color: {BACKGROUND};
    border: none;
    padding: 2px;
    spacing: 2px;
}}
QToolBar::separator {{
    background-color: {BORDER};
    width: 1px;
    margin: 8px 6px;
}}
QPlainTextEdit#commitMessageEdit {{
    font-family: "{UI_FONT_FAMILY}", sans-serif;
    font-size: 10pt;
}}
QPlainTextEdit#terminalOutput, QLineEdit#terminalInput {{
    font-family: "{MONO_FONT_FAMILY}", monospace;
}}

QToolBar#mainToolbar {{
    background-color: {BACKGROUND};
    border: none;
    border-bottom: 1px solid {BORDER};
    padding: 5px 10px;
    spacing: 0;
}}
QToolBar#mainToolbar QWidget#toolbarGroup,
QToolBar#mainToolbar QWidget#toolbarGap,
QToolBar#mainToolbar QWidget#toolbarStretch {{
    background-color: transparent;
    border: none;
}}
QToolBar#mainToolbar QToolButton {{
    color: {TEXT};
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 4px 8px;
    margin: 0;
    font-size: 9.5pt;
}}
QToolBar#mainToolbar QToolButton:hover {{
    background-color: {SURFACE};
}}
QToolBar#mainToolbar QToolButton:pressed,
QToolBar#mainToolbar QToolButton:checked {{
    background-color: {BORDER};
}}
QToolBar#mainToolbar QToolButton:disabled {{
    color: {TEXT_MUTED};
    background-color: transparent;
}}
QToolBar#mainToolbar QToolButton#toolbarPrimaryButton {{
    font-weight: 600;
}}
QToolBar#mainToolbar QToolButton#toolbarUtilityButton {{
    min-width: 26px;
    padding-left: 5px;
    padding-right: 5px;
}}
QToolBar#mainToolbar QToolButton#toolbarMenuButton::menu-indicator {{
    subcontrol-origin: padding;
    subcontrol-position: right center;
    width: 9px;
    height: 9px;
    right: 5px;
}}
QToolBar#mainToolbar QToolButton#toolbarMenuButton {{
    padding-right: 18px;
}}

/* ---- onglets : texte gris, onglet actif souligné en couleur de texte ---- */
QTabWidget::pane {{
    border: none;
    border-top: 1px solid {BORDER};
    top: -1px;
}}
QTabBar::tab {{
    background: transparent;
    color: {TEXT_MUTED};
    padding: 7px 12px;
    border: none;
    border-bottom: 2px solid transparent;
}}
QTabBar::tab:hover {{
    color: {TEXT};
}}
QTabBar::tab:selected {{
    color: {TEXT};
    border-bottom: 2px solid {TEXT};
}}

QTabWidget#inspectorTabs::pane {{
    background-color: {BACKGROUND};
    border: none;
    border-top: 1px solid {BORDER};
    top: 0;
}}
QTabBar#inspectorTabBar {{
    background-color: {BACKGROUND};
}}
QTabBar#inspectorTabBar::tab {{
    color: {TEXT_MUTED};
    background-color: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    margin: 4px 4px 0 4px;
    padding: 8px 10px;
    font-size: 9.5pt;
    font-weight: 500;
}}
QTabBar#inspectorTabBar::tab:hover {{
    color: {TEXT};
}}
QTabBar#inspectorTabBar::tab:selected {{
    color: {TEXT};
    border-bottom: 2px solid {TEXT};
}}

/* ---- menus : popovers clairs, arrondis, sans ombre portée Qt ---- */
QMenuBar {{
    background-color: {BACKGROUND};
    border: none;
    padding: 2px 4px;
}}
QMenuBar::item {{
    color: {TEXT_MUTED};
    padding: 4px 8px;
    border-radius: 4px;
    background: transparent;
}}
QMenuBar::item:selected {{
    background-color: {SURFACE};
    color: {TEXT};
}}
QMenu {{
    background-color: {ELEVATED};
    border: 1px solid {BORDER};
    border-radius: 6px;
    padding: 5px;
}}
QMenu::item {{
    color: {TEXT};
    padding: 5px 24px 5px 8px;
    border-radius: 4px;
}}
QMenu::item:selected {{
    background-color: {SURFACE};
    color: {TEXT};
}}
QMenu::item:disabled {{
    color: {TEXT_MUTED};
}}
QMenu::separator {{
    height: 1px;
    background: {BORDER};
    margin: 5px 2px;
}}
QMenu::icon {{
    padding-left: 6px;
}}

/* ---- barres de défilement fines ---- */
QScrollBar:vertical {{
    background: transparent;
    width: 9px;
    margin: 2px;
}}
QScrollBar::handle:vertical {{
    background: {SCROLL_THUMB};
    border-radius: 2px;
    min-height: 28px;
}}
QScrollBar:horizontal {{
    background: transparent;
    height: 9px;
    margin: 2px;
}}
QScrollBar::handle:horizontal {{
    background: {SCROLL_THUMB};
    border-radius: 2px;
    min-width: 28px;
}}
QScrollBar::handle:hover {{
    background: {TEXT_MUTED};
}}
QScrollBar::add-line, QScrollBar::sub-line {{
    height: 0; width: 0;
}}
QScrollBar::add-page, QScrollBar::sub-page {{
    background: transparent;
}}

/* ---- divers ---- */
QSplitter::handle {{
    background-color: {BORDER};
}}
QSplitter::handle:horizontal {{ width: 1px; }}
QSplitter::handle:vertical {{ height: 1px; }}

QDockWidget {{
    titlebar-close-icon: none;
    titlebar-normal-icon: none;
}}
QDockWidget::title {{
    background-color: {BACKGROUND};
    border-top: 1px solid {BORDER};
    padding: 6px 12px;
    color: {TEXT_MUTED};
}}

QStatusBar {{
    background-color: {BACKGROUND};
    color: {TEXT_MUTED};
    border-top: 1px solid {BORDER};
}}
QStatusBar::item {{
    border: none;
}}

QProgressBar {{
    background-color: {SURFACE};
    border: none;
    border-radius: 3px;
}}
QProgressBar::chunk {{
    background-color: {ACCENT};
    border-radius: 3px;
}}

QLabel {{
    color: {TEXT_MUTED};
    background: transparent;
}}

QToolTip {{
    background-color: #0f0f0f;
    color: #ffffff;
    border: none;
    border-radius: 4px;
    padding: 4px 7px;
}}

QCheckBox, QRadioButton {{
    background: transparent;
    spacing: 7px;
}}

/* ---- page d'accueil façon page Notion ---- */
QWidget#welcomeColumn {{
    background: transparent;
}}
QLabel#welcomeTitle {{
    color: {TEXT};
    font-size: 30pt;
    font-weight: 700;
}}
QLabel#welcomeSubtitle {{
    color: {TEXT_MUTED};
    font-size: 11pt;
}}
QPushButton#welcomeRecentButton {{
    color: {TEXT};
    background-color: transparent;
    border: none;
    border-radius: 4px;
    padding: 6px 8px;
    text-align: left;
}}
QPushButton#welcomeRecentButton:hover {{
    background-color: {SURFACE};
}}

/* ---- inspecteur de commit : titre de page + propriétés ---- */
QLabel#pageTitle {{
    color: {TEXT};
    font-size: 13pt;
    font-weight: 700;
}}
QLabel#propertyName {{
    color: {TEXT_MUTED};
}}
QLabel#propertyValue {{
    color: {TEXT};
}}
QLabel#monoValue {{
    color: {TEXT_MUTED};
    font-family: "{MONO_FONT_FAMILY}", monospace;
}}

QMessageBox, QInputDialog, QFileDialog, QDialog {{
    background-color: {BACKGROUND};
}}
"""


def apply_theme(app, mode: str) -> str:
    """Apply a requested mode and return the resolved light/dark mode."""
    effective = resolve_theme_mode(mode, system_uses_dark_mode(app))
    configure_fonts(app)
    palette = _DARK if effective == THEME_DARK else _LIGHT
    if _instance_hue is not None:
        palette = _tinted(palette, _instance_hue)
    _set_palette(palette, effective)
    app.setStyleSheet(build_stylesheet())
    return effective


# Backward-compatible startup constant for callers that still import it.
DARK_STYLESHEET = build_stylesheet()
