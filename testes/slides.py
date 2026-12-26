"""Apresentação de mentira: mostra slides em tela cheia e anota cada tecla."""

import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402

TITULOS = ["Resultados do semestre", "O que aprendemos", "Próximos passos"]


def abrir(app):
    j = Gtk.ApplicationWindow(application=app, title="Slides")
    css = Gtk.CssProvider()
    css.load_from_string("window{background:#fff;color:#1c1c24;} .t{font-size:58px;font-weight:800;"
                         "color:#1a5fb4;} .c{font-size:32px;}")
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 800)
    c = Gtk.Box(orientation=1, spacing=36, margin_top=90, margin_start=100)
    t, n = Gtk.Label(xalign=0), Gtk.Label(xalign=0)
    t.add_css_class("t")
    c.append(t)
    for linha in ("Mais alunos nas oficinas", "Três turmas novas", "Material todo revisado"):
        r = Gtk.Label(label="•  " + linha, xalign=0)
        r.add_css_class("c")
        c.append(r)
    c.append(n)
    j.set_child(c)
    atual = [0]

    def mostrar():
        t.set_label(TITULOS[atual[0]])
        n.set_label(f"{atual[0] + 1} de {len(TITULOS)}")

    def tecla(_c, valor, _k, _m):
        nome = Gdk.keyval_name(valor)
        passo = {"Page_Down": 1, "Page_Up": -1}.get(nome, 0)
        atual[0] = max(0, min(len(TITULOS) - 1, atual[0] + passo))
        mostrar()
        with open(sys.argv[1], "a", encoding="utf-8") as f:
            f.write(nome + "\n")
        return True
    k = Gtk.EventControllerKey()
    k.connect("key-pressed", tecla)
    j.add_controller(k)
    mostrar()
    j.fullscreen()
    j.present()


app = Gtk.Application(application_id="io.h100.TesteSlides")
app.connect("activate", abrir)
app.run([])
