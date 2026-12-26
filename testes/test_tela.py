"""Abre um Niri de verdade, isolado, com o app e um H100 simulado.

O Niri roda numa janela de um GNOME sem monitor. Nada toca na sessão de quem roda:
pastas, barramentos e tela são próprios.
H100_FOTOS=/pasta guarda capturas. H100_APP=/caminho testa outro executável.
O aplicativo roda sem nenhum programa do sistema no PATH: tem de bastar sozinho.
"""

import contextlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf, Gio, GLib  # noqa: E402

AQUI = os.path.dirname(os.path.abspath(__file__))
APP = os.environ.get("H100_APP") or os.path.join(
    os.path.dirname(AQUI), "target/release/h100-apresentador")
NOSSO = "io.h100.Apresentador"
VIGIA = "org.kde.StatusNotifierWatcher"
MENU = "com.canonical.dbusmenu"
CONFIG = """
hotkey-overlay { skip-at-startup; }
animations { off; }
prefer-no-csd
gestures {
    hot-corners { off; }
}
layout {
    focus-ring { off; }
}
window-rule {
    match app-id="TesteSlides"
    open-fullscreen true
}
window-rule {
    match app-id="Apresentador"
    default-column-width { proportion 1.0; }
}
"""


@unittest.skipUnless(all(map(shutil.which, ("gnome-shell", "niri", "grim"))),
                     "precisa de gnome-shell, niri e grim")
class Tela(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.casa = tempfile.mkdtemp(prefix="h100-")
        cls.procs = []
        cls.addClassCleanup(cls.arrumar)
        cls.fotos = os.environ.get("H100_FOTOS") or cls.casa
        os.makedirs(cls.fotos, exist_ok=True)
        c = lambda *p: os.path.join(cls.casa, *p)  # noqa: E731
        for p in ("run", "config/glib-2.0/settings", "data", "cache", "state"):
            os.makedirs(c(p), mode=0o700)
        with open(c("config/glib-2.0/settings/keyfile"), "w") as f:
            f.write("[org/gnome/shell]\nwelcome-dialog-last-shown-version='99'\n"
                    "[org/gnome/desktop/interface]\nenable-animations=false\n")
        with open(c("niri.kdl"), "w") as f:
            f.write(CONFIG)
        amb = {k: v for k, v in os.environ.items() if not k.startswith(
            ("DBUS_", "WAYLAND", "DISPLAY", "XDG_", "GNOME_", "XAUTH", "NIRI"))}
        amb.update(HOME=cls.casa, XDG_RUNTIME_DIR=c("run"), XDG_CONFIG_HOME=c("config"),
                   XDG_DATA_HOME=c("data"), XDG_CACHE_HOME=c("cache"), XDG_STATE_HOME=c("state"),
                   GSETTINGS_BACKEND="keyfile", LANG="pt_BR.UTF-8", GTK_A11Y="none",
                   PYTHONDONTWRITEBYTECODE="1", GDK_BACKEND="wayland")
        bus = "unix:path=" + c("run/bus")
        # Nem o barramento do sistema: o teste não fala com o login da máquina.
        amb.update(DBUS_SESSION_BUS_ADDRESS=bus, DBUS_SYSTEM_BUS_ADDRESS=bus)
        cls.amb = amb
        cls.teclas = c("teclas")
        cls.abrir("dbus-daemon", "--session", "--nofork", "--address=" + bus)
        cls.ate(lambda: os.path.exists(c("run/bus")), "barramento")
        cls.bus = Gio.DBusConnection.new_for_address_sync(
            bus, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        cls.abrir("gnome-shell", "--headless", "--wayland", "--no-x11", "--unsafe-mode",
                  "--virtual-monitor", "1280x720", "--wayland-display", "fora")
        cls.ate(lambda: cls.js("Main.layoutManager._startingUp === false"), "GNOME", 40)
        cls.js("Main.overview.hide(), global.t = imports.gi.Clutter.get_default_backend()"
               ".get_default_seat().create_virtual_device("
               "imports.gi.Clutter.InputDeviceType.POINTER_DEVICE), 1")
        amb["WAYLAND_DISPLAY"] = "fora"
        cls.abrir("niri", "-c", c("niri.kdl"))
        cls.ate(lambda: cls.log("niri", r"listening on Wayland socket: (\S+)"), "Niri", 20)
        amb["WAYLAND_DISPLAY"] = cls.log("niri", r"listening on Wayland socket: (\S+)")
        amb["NIRI_SOCKET"] = cls.log("niri", r"IPC listening on: (\S+)")
        cls.ate(lambda: cls.js("global.get_window_actors().length") == 1, "janela do Niri")
        cls.js("global.get_window_actors()[0].meta_window.make_fullscreen(), 1")
        cls.ate(lambda: next(iter(cls.niri("outputs").values()))["logical"]["width"] == 1280,
                "tela cheia")
        cls.abrir(sys.executable, os.path.join(AQUI, "slides.py"), cls.teclas)
        cls.ate(lambda: cls.foco() == "io.h100.TesteSlides", "slides")
        cls.app = cls.abrir_app("--simular")
        cls.ate(lambda: any(j["app_id"] == NOSSO for j in cls.niri("windows")), "janela")

    @classmethod
    def abrir_app(cls, *opcoes):
        return cls.abrir(APP, *opcoes, amb={
            k: cls.amb[k] for k in ("HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME",
                                    "WAYLAND_DISPLAY", "NIRI_SOCKET")})

    @classmethod
    def abrir(cls, *cmd, amb=None):
        with open(os.path.join(cls.casa, os.path.basename(cmd[0]) + ".log"), "a") as log:
            p = subprocess.Popen(cmd, env=amb or cls.amb, stdout=log, stderr=log,
                                 start_new_session=True)
        cls.procs.append(p)
        return p

    @classmethod
    def arrumar(cls):
        for p in reversed(cls.procs):
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(3)
                except subprocess.TimeoutExpired:
                    os.killpg(p.pid, signal.SIGKILL)
        if os.environ.get("H100_FOTOS"):
            for n in os.listdir(cls.casa):
                if n.endswith(".log"):
                    shutil.copy(os.path.join(cls.casa, n), cls.fotos)
        shutil.rmtree(cls.casa, ignore_errors=True)

    @classmethod
    def log(cls, nome, padrao):
        with open(os.path.join(cls.casa, nome + ".log"), encoding="utf-8") as f:
            m = re.search(padrao, re.sub(r"\x1b\[[0-9;]*m", "", f.read()))
        return m and m.group(1)

    @staticmethod
    def ate(cond, o_que, limite=10):
        fim = time.monotonic() + limite
        while time.monotonic() < fim:
            try:
                if cond():
                    return
            except (GLib.Error, subprocess.CalledProcessError):
                pass
            time.sleep(.05)
        raise AssertionError(f"tempo esgotado esperando: {o_que}")

    @classmethod
    def js(cls, codigo):
        ok, texto = cls.bus.call_sync(
            "org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell", "Eval",
            GLib.Variant("(s)", (codigo,)), None, 0, 5000, None).unpack()
        if not ok:
            raise AssertionError(texto)
        return json.loads(texto) if texto else None

    @classmethod
    def rodar(cls, *cmd):
        return subprocess.run(cmd, env=cls.amb, check=True, capture_output=True, timeout=10).stdout

    @classmethod
    def niri(cls, *cmd):
        return json.loads(cls.rodar("niri", "msg", "--json", *cmd) or "null")

    @classmethod
    def foco(cls):
        return (cls.niri("focused-window") or {}).get("app_id")

    def camada(self):
        return any(c["namespace"] == "h100-efeitos" for c in self.niri("layers"))

    def ponteiro(self, x, y):
        for d in (1, 0):  # dois passos: sempre há movimento
            self.js("global.t.notify_absolute_motion("
                    f"imports.gi.GLib.get_monotonic_time(), {x + d}, {y}), 1")
        time.sleep(.1)

    def tem_seta(self):
        com, sem = self.foto("com-seta"), self.foto("sem-seta", seta=False)
        return any(com(x, y) != sem(x, y) for x in range(890, 930) for y in range(490, 535))

    @contextlib.contextmanager
    def vigia(self):
        """O lado da barra: anota quem se registra."""
        nomes = []

        def chamada(_bus, _de, _caminho, _interface, _membro, corpo, resposta):
            nomes.append(corpo.unpack()[0])
            resposta.return_value(None)

        no = Gio.DBusNodeInfo.new_for_xml(
            f"<node><interface name='{VIGIA}'><method name='RegisterStatusNotifierItem'>"
            "<arg type='s' direction='in'/></method></interface></node>")
        registro = self.bus.register_object("/StatusNotifierWatcher", no.interfaces[0], chamada)
        dbus = ("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus")
        self.chamar(*dbus, "RequestName", GLib.Variant("(su)", (VIGIA, 4)))
        try:
            yield nomes
        finally:
            self.chamar(*dbus, "ReleaseName", GLib.Variant("(s)", (VIGIA,)))
            self.bus.unregister_object(registro)

    @staticmethod
    def girar():
        while GLib.MainContext.default().iteration(False):
            pass

    def chamar(self, nome, caminho, interface, membro, corpo):
        return self.bus.call_sync(nome, caminho, interface, membro, corpo, None, 0, 3000,
                                  None).unpack()

    def do_icone(self, nome, qual):
        return self.chamar(nome, "/StatusNotifierItem", "org.freedesktop.DBus.Properties", "Get",
                           GLib.Variant("(ss)", ("org.kde.StatusNotifierItem", qual)))[0]

    def menu(self, nome):
        _, (_, _, itens) = self.chamar(nome, "/MenuBar", MENU, "GetLayout",
                                       GLib.Variant("(iias)", (0, -1, [])))
        return {p["label"]: i for i, p, _ in itens if "label" in p}

    def clicar(self, nome, item):
        self.chamar(nome, "/MenuBar", MENU, "Event",
                    GLib.Variant("(isvu)", (item, "clicked", GLib.Variant("i", 0), 0)))

    def botao(self, qual="PRIMARY"):
        for e in ("PRESSED", "RELEASED"):
            self.js("global.t.notify_button(imports.gi.GLib.get_monotonic_time(), "
                    f"imports.gi.Clutter.BUTTON_{qual}, imports.gi.Clutter.ButtonState.{e}), 1")

    def fazer(self, *opcoes):
        self.rodar(APP, *opcoes)

    def foto(self, nome, seta=True):
        time.sleep(.35)
        caminho = os.path.join(self.fotos, nome + ".png")
        self.rodar("grim", *(["-c"] if seta else []), caminho)
        p = GdkPixbuf.Pixbuf.new_from_file(caminho)
        dados, passo, canais = p.get_pixels(), p.get_rowstride(), p.get_n_channels()
        return lambda x, y: tuple(dados[y * passo + x * canais:][:3])

    def claro(self, cor):
        self.assertGreater(min(cor), 250)

    def focar(self, app):
        alvo = next(j["id"] for j in self.niri("windows") if j["app_id"] == app)
        self.rodar("niri", "msg", "action", "focus-window", "--id", str(alvo))
        self.ate(lambda: self.foco() == app, app)

    def lidas(self):
        try:
            with open(self.teclas, encoding="utf-8") as f:
                return f.read().split()
        except OSError:
            return []

    def preparar(self, **mudancas):
        """Troca as preferências e abre de novo o aplicativo, sem janela."""
        self.fazer("--fazer", "encerrar")
        self.ate(lambda: not any(j["app_id"] == NOSSO for j in self.niri("windows")), "fechar")
        time.sleep(.6)
        pasta = os.path.join(self.casa, "config/h100-apresentador")
        os.makedirs(pasta, exist_ok=True)
        with open(os.path.join(pasta, "config.json"), "w") as f:
            json.dump(mudancas, f)
        type(self).app = self.abrir_app("--simular", "--fundo")
        self.ate(lambda: any(n.endswith(".sock") and n.startswith("h100-")
                             for n in os.listdir(os.path.join(self.casa, "run"))),
                 "aplicativo")
        time.sleep(.3)

    def experimentar(self):
        self.fazer("--fazer", "testar")
        self.ate(self.camada, "efeito na tela", 3)

    def conferir_lente(self, antes, lupa, cx, cy, meio):
        """Cada ponto da lente mostra o que está na metade da distância até o centro."""
        # Conta à parte onde há letras: o fundo branco sozinho passaria sempre.
        iguais, total = {True: 0, False: 0}, {True: 0, False: 0}
        for x in range(cx - meio, cx + meio, 2):
            for y in range(cy - meio, cy + meio, 2):
                a, b = lupa(x, y), antes(cx + (x - cx) // 2, cy + (y - cy) // 2)
                letra = min(b) < 120
                total[letra] += 1
                iguais[letra] += max(abs(i - k) for i, k in zip(a, b)) < 110
        self.assertGreater(total[True], 200)
        self.assertGreater(iguais[True] / total[True], .85)
        self.assertGreater(iguais[False] / total[False], .95)

    def test_0_janela_e_teclas(self):
        """Com o foco no aplicativo, a tecla tem de ir para os slides."""
        self.focar(NOSSO)
        time.sleep(.5)
        self.foto("janela")
        self.assertEqual(self.foco(), NOSSO)
        self.fazer("--fazer", "proximo")
        self.ate(lambda: self.lidas() == ["Page_Down"], "próximo")
        self.assertEqual(self.foco(), "io.h100.TesteSlides")
        for pedido in ("anterior", "iniciar", "sair"):
            antes = len(self.lidas())
            self.fazer("--fazer", pedido)
            self.ate(lambda: len(self.lidas()) > antes, pedido)
        self.assertEqual(self.lidas(), ["Page_Down", "Page_Up", "F5", "Escape"])

    def test_1_botoes_do_aparelho_simulado(self):
        """Clica de verdade em "Segurar círculo" na janela; o efeito aparece."""
        self.focar(NOSSO)
        achou = False
        for y in range(570, 520, -20):  # procura a linha de botões
            self.ponteiro(472, y)
            self.botao()
            time.sleep(.2)
            if self.camada():
                achou = True
                break
        self.assertTrue(achou, "o efeito não abriu")

    def test_2_holofote(self):
        self.preparar(efeito=0)
        self.focar("io.h100.TesteSlides")
        self.ponteiro(330, 230)
        limpa = self.foto("slides")
        self.claro(limpa(1000, 600))
        self.experimentar()  # o ponteiro está parado: a posição tem de vir mesmo assim
        cor = self.foto("holofote")
        self.claro(cor(330, 280))
        self.assertLess(max(cor(1000, 600)), 100)
        self.ponteiro(900, 500)
        cor = self.foto("holofote-andou")
        self.claro(cor(900, 550))
        self.assertLess(max(cor(330, 280)), 100)
        self.ate(lambda: not self.camada(), "efeito sumir")
        self.claro(self.foto("depois")(1000, 600))

    def test_3_lupa(self):
        self.preparar(efeito=1, zoom=2)
        self.focar("io.h100.TesteSlides")
        self.ponteiro(330, 230)
        antes = self.foto("slides")
        self.experimentar()
        lupa = self.foto("lupa")
        self.claro(lupa(1000, 600))
        self.conferir_lente(antes, lupa, 330, 230, 90)
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_4_laser(self):
        self.preparar(efeito=2, cor="#00d020")
        self.focar("io.h100.TesteSlides")
        self.ponteiro(900, 500)
        self.experimentar()
        r, g, b = self.foto("laser")(903, 503)
        self.assertGreater(g, 180)
        self.assertLess(max(r, b), 150)
        self.ate(lambda: not self.camada(), "efeito sumir")

    def conferir_seta(self, efeito):
        """A seta some durante o efeito, a não ser que a pessoa peça para mostrar."""
        for mostrar in (False, True):
            with self.subTest(mostrar=mostrar):
                self.preparar(efeito=efeito, mostrar_seta=mostrar)
                self.focar("io.h100.TesteSlides")
                self.ponteiro(900, 500)
                self.assertTrue(self.tem_seta(), "sem efeito a seta aparece")
                self.experimentar()
                self.assertEqual(self.tem_seta(), mostrar)
                self.ate(lambda: not self.camada(), "efeito sumir")
                self.assertTrue(self.tem_seta(), "a seta volta")

    def test_4_seta_no_holofote(self):
        self.conferir_seta(0)

    def test_4_seta_na_lupa(self):
        self.conferir_seta(1)

    def test_4_seta_no_laser(self):
        self.conferir_seta(2)

    def test_5_tela_preta_e_clique(self):
        self.preparar()
        self.fazer("--fazer", "preta")
        self.ate(self.camada, "tela preta")
        cor = self.foto("preta")
        self.assertEqual({cor(x, y) for x in range(5, 1280, 90) for y in range(5, 720, 90)},
                         {(0, 0, 0)})
        self.ponteiro(600, 400)
        self.botao()
        self.ate(lambda: not self.camada(), "clique sai da tela preta")

    def test_6_travou_limpa_a_tela(self):
        self.preparar()
        self.fazer("--fazer", "preta")
        self.ate(self.camada, "tela preta")
        self.app.kill()
        self.app.wait()
        self.ate(lambda: not self.camada(), "limpeza")

    def test_6_bandeja(self):
        """Uma barra de mentira registra o ícone, lê o menu e clica em cada item."""
        self.preparar(minutos=20)
        with self.vigia() as nomes:
            self.ate(lambda: self.girar() or nomes, "registro ao abrir a barra")
            nome = nomes[0]
            self.assertIn("Simulando um H100", str(self.do_icone(nome, "ToolTip")))
            tamanhos = [(a, b, len(d)) for a, b, d in self.do_icone(nome, "IconPixmap")]
            self.assertEqual(tamanhos, [(n, n, n * n * 4) for n in (22, 32, 48, 64)])
            itens = self.menu(nome)
            self.assertEqual(list(itens), ["Abrir a janela", "Tela preta",
                                           "Iniciar o tempo (20 min)", "Encerrar"])
            self.clicar(nome, itens["Tela preta"])
            self.ate(self.camada, "tela preta pelo menu")
            self.ate(lambda: "Sair da tela preta" in self.menu(nome), "menu mudar")
            self.clicar(nome, itens["Tela preta"])
            self.ate(lambda: not self.camada(), "sair da tela preta")
            self.clicar(nome, itens["Iniciar o tempo (20 min)"])
            self.ate(lambda: "Parar o tempo" in self.menu(nome), "tempo correndo")
            self.assertIn("Faltam 20 min", str(self.do_icone(nome, "ToolTip")))
            janela = lambda: any(j["app_id"] == NOSSO for j in self.niri("windows"))  # noqa: E731
            self.assertFalse(janela())
            self.chamar(nome, "/StatusNotifierItem", "org.kde.StatusNotifierItem", "Activate",
                        GLib.Variant("(ii)", (0, 0)))
            self.ate(janela, "clique abre a janela")
        with self.vigia() as nomes:
            self.ate(lambda: self.girar() or nomes, "registro quando a barra reinicia")
            self.clicar(nomes[0], self.menu(nomes[0])["Encerrar"])
            self.assertEqual(self.app.wait(5), 0)

    @unittest.skipUnless(shutil.which("waybar"), "precisa da Waybar")
    def test_6_bandeja_na_waybar(self):
        """Com a barra de verdade: clica no ícone e depois num item do menu."""
        self.preparar()
        config = os.path.join(self.casa, "waybar.json")
        with open(config, "w") as f:
            json.dump({"layer": "overlay", "position": "bottom", "height": 30,
                       "modules-right": ["tray"], "tray": {"icon-size": 22}}, f)
        estilo = os.path.join(self.casa, "waybar.css")
        with open(estilo, "w") as f:
            f.write("window { background: #202020; color: #fff; } menu { color: #222; }")
        barra = self.abrir("waybar", "-c", config, "-s", estilo)
        self.addCleanup(lambda: (barra.terminate(), barra.wait()))

        def achar():
            cor = self.foto("waybar", seta=False)
            return [(x, y) for x in range(900, 1280) for y in range(688, 720)
                    if cor(x, y) == (0x1C, 0x63, 0xC4)]

        self.ate(achar, "ícone na barra", 15)
        pontos = achar()
        x, y = pontos[len(pontos) // 2]
        self.ponteiro(x, y)
        time.sleep(1)
        self.foto("waybar-dica")
        antes = self.foto("waybar-antes", seta=False)
        self.botao("SECONDARY")
        time.sleep(.5)
        menu = self.foto("waybar-menu", seta=False)
        mudou = [(a, b) for a in range(900, 1280, 4) for b in range(400, 688, 4)
                 if antes(a, b) != menu(a, b)]
        self.assertGreater(len(mudou), 100, "o menu não abriu")
        self.ponteiro(x - 60, y - 88)  # o segundo item
        self.foto("waybar-item")
        self.botao()
        self.ate(self.camada, "tela preta pelo menu da barra")
        self.fazer("--fazer", "preta")
        self.ate(lambda: not self.camada(), "sair da tela preta")
        self.ponteiro(x, y)
        self.botao()
        self.ate(lambda: any(j["app_id"] == NOSSO for j in self.niri("windows")), "janela")

    def test_7_funcao_desconhecida(self):
        with self.assertRaises(subprocess.CalledProcessError):
            self.fazer("--fazer", "voar")

    def test_8_abas(self):
        self.preparar(efeito=0)
        self.fazer()
        self.ate(lambda: any(j["app_id"] == NOSSO for j in self.niri("windows")), "janela")
        self.focar(NOSSO)
        fotos = [self.foto("aba-apresentar")]
        for x, nome in ((640, "efeitos"), (760, "aparelho")):
            self.ponteiro(x, 26)
            self.botao()
            self.ponteiro(30, 700)
            fotos.append(self.foto("aba-" + nome))
        pontos = [(x, y) for x in range(360, 920, 7) for y in range(60, 720, 7)]
        for a, b in ((0, 1), (1, 2)):
            self.assertGreater(sum(fotos[a](*p) != fotos[b](*p) for p in pontos), 300)

    def test_9_tela_ampliada_e_janela_estreita(self):
        """Escala de 150%, comum em notebook, e a janela em meia tela."""
        saida = next(iter(self.niri("outputs")))
        self.rodar("niri", "msg", "output", saida, "scale", "1.5")
        self.addCleanup(self.rodar, "niri", "msg", "output", saida, "scale", "1")
        self.ate(lambda: self.niri("outputs")[saida]["logical"]["scale"] == 1.5, "escala")
        self.preparar(efeito=1, zoom=2)
        self.focar("io.h100.TesteSlides")
        self.ponteiro(330, 345)
        antes = self.foto("ampliada-slides")
        self.experimentar()
        self.conferir_lente(antes, self.foto("ampliada-lupa"), 330, 345, 130)
        self.ate(lambda: not self.camada(), "efeito sumir")
        self.fazer("--fazer", "tempo")
        self.foto("ampliada-tempo")
        self.fazer()
        self.ate(lambda: any(j["app_id"] == NOSSO for j in self.niri("windows")), "janela")
        self.focar(NOSSO)
        self.rodar("niri", "msg", "action", "set-column-width", "50%")
        time.sleep(.3)
        self.foto("estreita")

    @classmethod
    def tearDownClass(cls):
        with open(os.path.join(cls.casa, "h100-apresentador.log"), encoding="utf-8") as f:
            texto = f.read()
        assert "panicked" not in texto and "recusou" not in texto, texto


if __name__ == "__main__":
    unittest.main()
