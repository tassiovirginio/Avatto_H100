"""Abre um Niri de verdade, isolado, com o app e um H100 simulado.

O Niri roda numa janela de um GNOME sem monitor. Nada toca na sessão de quem roda:
pastas, barramentos e tela são próprios.
H100_FOTOS=/pasta guarda capturas. H100_APP=/caminho testa outro executável, inclusive o AppImage.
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
                                    "WAYLAND_DISPLAY", "NIRI_SOCKET")} | cls.fuse())

    @classmethod
    def fuse(cls):
        """O AppImage precisa de um único programa do sistema, para se abrir."""
        if not APP.endswith(".AppImage"):
            return {}
        pasta = os.path.join(cls.casa, "fuse")
        if not os.path.exists(pasta):
            os.mkdir(pasta)
            os.symlink(shutil.which("fusermount3"), os.path.join(pasta, "fusermount3"))
        return {"PATH": pasta}

    @classmethod
    def abrir(cls, *cmd, amb=None):
        with open(os.path.join(cls.casa, 
                               "h100-apresentador" if cmd[0] == APP else os.path.basename(cmd[0])) + ".log", "a") as log:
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

    @classmethod
    def ponteiro(cls, x, y):
        for d in (1, 0):  # dois passos: sempre há movimento
            cls.js("global.t.notify_absolute_motion("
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

    @classmethod
    def tecla_do_mouse(cls, estado, qual="PRIMARY"):
        cls.js("global.t.notify_button(imports.gi.GLib.get_monotonic_time(), "
                f"imports.gi.Clutter.BUTTON_{qual}, imports.gi.Clutter.ButtonState.{estado}), 1")

    @classmethod
    def botao(cls, qual="PRIMARY"):
        for e in ("PRESSED", "RELEASED"):
            cls.tecla_do_mouse(e, qual)

    def arrastar(self, *pontos):
        """Aperta no primeiro ponto, passa pelos outros e solta no último."""
        self.ponteiro(*pontos[0])
        self.tecla_do_mouse("PRESSED")
        for (ax, ay), (bx, by) in zip(pontos, pontos[1:]):
            for i in range(1, 9):
                self.js("global.t.notify_absolute_motion(imports.gi.GLib.get_monotonic_time(), "
                        f"{ax + (bx - ax) * i / 8}, {ay + (by - ay) * i / 8}), 1")
                time.sleep(.015)
        self.tecla_do_mouse("RELEASED")

    def bordas(self, cor, area=(240, 180, 420, 280)):
        """Quantas passagens bruscas de claro para escuro: é o que torna a letra legível."""
        x0, y0, x1, y1 = area
        return sum(abs(cor(x, y)[1] - cor(x + 1, y)[1]) > 90
                   for x in range(x0, x1) for y in range(y0, y1))

    def comecar(self, **prefs):
        """Slides na frente, ponteiro longe do texto; devolve o slide limpo."""
        self.preparar(**prefs)
        self.focar("io.h100.TesteSlides")
        self.ponteiro(900, 500)
        limpa = self.foto("slides", seta=False)
        self.assertGreater(self.bordas(limpa), 100)
        return limpa

    def guardado(self):
        with open(os.path.join(self.casa, "config/h100-apresentador/config.json")) as f:
            return json.load(f)

    def abrir_janela(self):
        self.fazer()
        self.ate(lambda: any(j["app_id"] == NOSSO for j in self.niri("windows")), "janela")
        self.focar(NOSSO)
        time.sleep(.3)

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

    def test_a_faixa(self):
        self.comecar(efeito=3)
        self.ponteiro(330, 230)
        self.experimentar()
        cor = self.foto("faixa")
        for x in (20, 640, 1260):
            self.claro(cor(x, 262))
        self.assertLess(max(cor(1000, 600)), 100)
        self.assertLess(max(cor(330, 60)), 100)
        self.ponteiro(330, 600)  # acompanha a altura
        cor = self.foto("faixa-desceu")
        self.claro(cor(1000, 600))
        self.assertLess(max(cor(1260, 262)), 100)
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_a_laser_com_rastro(self):
        limpa = self.comecar(efeito=4, cor="#ff0000", velocidade=50)
        self.experimentar()
        self.ponteiro(700, 600)
        for x in range(700, 1001, 20):
            self.js("global.t.notify_absolute_motion("
                    f"imports.gi.GLib.get_monotonic_time(), {x}, 600), 1")
            time.sleep(.01)
        caminho = os.path.join(self.fotos, "rastro.png")
        self.rodar("grim", caminho)  # logo, antes de a cauda sumir
        p = GdkPixbuf.Pixbuf.new_from_file(caminho)
        d, passo, n = p.get_pixels(), p.get_rowstride(), p.get_n_channels()
        cauda = [d[600 * passo + x * n + 1] for x in range(720, 861, 20)]
        self.assertLess(max(cauda), 250)
        self.assertGreater(cauda[0], cauda[-1], "a cauda clareia para trás")
        time.sleep(.8)
        cor = self.foto("rastro-sumiu")
        self.assertEqual(cor(840, 600), limpa(840, 600))
        self.assertLess(cor(1003, 603)[1], 150)  # o ponto continua
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_a_tinta_que_some(self):
        limpa = self.comecar(efeito=5, cor="#ff0000")
        self.experimentar()
        self.arrastar((700, 600), (1000, 600))
        cor = self.foto("tinta", seta=False)
        self.assertGreater(cor(850, 600)[0], 200)
        self.assertLess(cor(850, 600)[1], 60)
        self.ate(lambda: not self.camada(), "tinta e efeito sumirem", 12)
        self.assertEqual(self.foto("tinta-sumiu", seta=False)(850, 600), limpa(850, 600))

    def test_b_caixa(self):
        self.comecar(efeito=6)
        self.experimentar()
        cor = self.foto("caixa", seta=False)
        self.claro(cor(900, 500))
        self.claro(cor(1000, 450))  # canto que um círculo não alcança
        self.assertLess(max(cor(900, 680)), 100)
        self.assertLess(max(cor(330, 280)), 100)
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_b_desfoque(self):
        limpa = self.comecar(efeito=7)
        self.experimentar()
        fora = self.foto("desfoque", seta=False)
        self.assertEqual(self.bordas(fora), 0, "o texto em volta fica ilegível")
        self.claro(fora(900, 500))
        self.ponteiro(330, 230)
        dentro = self.foto("desfoque-no-texto", seta=False)
        meio = (290, 190, 370, 270)
        self.assertGreater(self.bordas(limpa, meio), 50)
        self.assertEqual(self.bordas(dentro, meio), self.bordas(limpa, meio))
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_b_anel(self):
        limpa = self.comecar(efeito=8, cor="#ff0000", tamanho=40)
        self.experimentar()
        cor = self.foto("anel-onda", seta=False)
        time.sleep(1)
        cor = self.foto("anel", seta=False)
        vermelhos = [x for x in range(900, 1100) if cor(x, 500)[0] > 200 and cor(x, 500)[1] < 80]
        self.assertTrue(vermelhos, "o anel aparece")
        self.assertLess(vermelhos[-1] - vermelhos[0], 12, "é um aro, não um disco")
        for ponto in ((900, 500), (1200, 600), (330, 280), (250, 200)):
            self.assertEqual(cor(*ponto), limpa(*ponto))
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_b_cortina(self):
        self.comecar(efeito=9)
        self.ponteiro(900, 400)
        self.experimentar()
        cor = self.foto("cortina")
        self.claro(cor(1000, 380))
        self.assertLess(max(cor(1000, 420)), 60)
        self.ponteiro(900, 650)
        cor = self.foto("cortina-desceu")
        self.claro(cor(1000, 600))
        self.assertLess(max(cor(1000, 700)), 60)
        self.ate(lambda: not self.camada(), "efeito sumir")

    def test_c_marca_texto(self):
        limpa = self.comecar(cor="#ffd000")
        self.fazer("--fazer", "marcar")
        self.ate(self.camada, "marca-texto")
        self.arrastar((240, 230), (420, 230))
        self.arrastar((700, 600), (1000, 600))
        cor = self.foto("marca-texto", seta=False)
        r, g, b = cor(850, 600)
        self.assertGreater(min(r, g), 180)
        self.assertLess(b, 200)
        self.assertGreater(self.bordas(cor), 50, "o texto continua legível")
        self.botao("SECONDARY")  # guarda a caneta; o grifo fica
        cor = self.foto("marca-texto-ficou", seta=False)
        self.assertEqual(cor(850, 600), (r, g, b))
        self.assertTrue(self.camada())
        # Com o grifo na tela o mouse atravessa: dá para usar a janela por baixo.
        self.abrir_janela()
        antes = self.foto("grifo-janela", seta=False)
        self.ponteiro(640, 26)
        self.botao()
        self.ponteiro(30, 700)
        depois = self.foto("grifo-janela-efeitos", seta=False)
        self.assertGreater(sum(antes(x, y) != depois(x, y) for x in range(360, 920, 7)
                               for y in range(60, 720, 7)), 300)
        self.fazer("--fazer", "limpar")
        self.ate(lambda: not self.camada(), "limpar")
        self.focar("io.h100.TesteSlides")
        self.assertEqual(self.foto("limpo", seta=False)(850, 600), limpa(850, 600))

    def test_c_quadro_branco(self):
        limpa = self.comecar(cor="#0000ff")
        self.fazer("--fazer", "quadro")
        self.ate(self.camada, "quadro")
        vazio = self.foto("quadro-vazio", seta=False)
        self.assertEqual(self.bordas(vazio), 0, "o slide não aparece")
        self.assertGreater(min(vazio(x, y)[0] for x in range(300, 400) for y in range(300, 400)), 200)
        self.arrastar((500, 200), (700, 400), (900, 200))
        riscado = self.foto("quadro", seta=False)
        self.assertLess(riscado(600, 300)[0], 60)
        self.botao("SECONDARY")
        self.ate(lambda: not self.camada(), "sair do quadro")
        self.assertEqual(self.foto("voltou", seta=False)(600, 300), limpa(600, 300))
        self.fazer("--fazer", "quadro")
        self.ate(self.camada, "quadro de novo")
        self.assertLess(self.foto("quadro-de-novo", seta=False)(600, 300)[0], 60)
        self.botao("MIDDLE")
        self.assertGreater(self.foto("quadro-limpo", seta=False)(600, 300)[0], 200)
        self.fazer("--fazer", "quadro")
        self.ate(lambda: not self.camada(), "atalho fecha")

    def test_c_tela_branca(self):
        self.comecar()
        self.fazer("--fazer", "branca")
        self.ate(self.camada, "tela branca")
        cor = self.foto("branca", seta=False)
        self.assertEqual({cor(x, y) for x in range(5, 1280, 90) for y in range(5, 720, 90)},
                         {(255, 255, 255)})
        self.botao()
        self.ate(lambda: not self.camada(), "clique sai da tela branca")

    def test_c_contagem(self):
        self.comecar(pausa=1)
        self.fazer("--fazer", "contagem")
        self.ate(self.camada, "contagem")
        fotos = [self.foto("contagem", seta=False)]
        time.sleep(1.5)
        fotos.append(self.foto("contagem-andou", seta=False))
        pontos = [(x, y) for x in range(200, 1080, 5) for y in range(150, 570, 5)]
        self.assertGreater(sum(fotos[0](*p) != fotos[1](*p) for p in pontos), 20)
        self.botao()
        self.ate(lambda: not self.camada(), "clique sai da contagem")

    def test_c_borrao(self):
        """O que foi escondido não pode aparecer nem na lupa, que fotografa a tela."""
        self.comecar(efeito=1, zoom=2)
        self.fazer("--fazer", "borrao")
        self.ate(self.camada, "borrão")
        self.arrastar((200, 150), (460, 310))
        self.botao("SECONDARY")
        cor = self.foto("borrao", seta=False)
        self.assertEqual(self.bordas(cor, (205, 155, 455, 305)), 0)
        self.assertTrue(self.camada())
        self.ponteiro(330, 230)
        self.experimentar()
        cor = self.foto("borrao-lupa", seta=False)
        self.assertLess(min(cor(330 + 135 + d, 230)[0] for d in range(-6, 7)), 200, "a lente")
        self.assertEqual(self.bordas(cor, (250, 150, 410, 310)), 0)
        time.sleep(5)
        cor = self.foto("borrao-depois", seta=False)
        self.assertEqual(self.bordas(cor, (205, 155, 455, 305)), 0)
        self.fazer("--fazer", "limpar")
        self.ate(lambda: not self.camada(), "limpar")

    def test_d_caixas_de_marcar(self):
        """Clica de verdade nas caixinhas: só o que ficou marcado entra no clique duplo."""
        self.preparar(efeito=0)
        self.abrir_janela()
        self.ponteiro(640, 26)
        self.botao()
        time.sleep(.3)
        coluna, linha = (383, 667), (346, 392, 438, 484, 530)
        for i in range(10):
            if i not in (2, 8):  # ficam o laser e o anel
                self.ponteiro(coluna[i % 2], linha[i // 2])
                self.botao()
        self.ponteiro(30, 700)
        self.foto("caixas")
        self.ate(lambda: self.guardado().get("desativados")
                 == "holofote lupa faixa rastro tinta caixa desfoque cortina", "guardar")
        self.assertIn(self.guardado()["efeito"], (2, 8), "passou para um marcado")
        self.ponteiro(520, 26)
        self.botao()
        time.sleep(.3)
        vistos = [self.guardado()["efeito"]]
        for _ in range(3):
            self.ponteiro(829, 547)  # "Clique duplo"
            self.botao()
            self.ate(lambda: self.guardado()["efeito"] != vistos[-1], "trocar de efeito")
            vistos.append(self.guardado()["efeito"])
            time.sleep(.5)
        self.assertEqual(sorted(set(vistos)), [2, 8])
        self.assertEqual(vistos[0], vistos[2])

    def test_d_nada_marcado(self):
        self.preparar(desativados="holofote lupa laser faixa rastro tinta caixa desfoque anel "
                                  "cortina marcar quadro branca contagem borrao")
        # Em rajada: um aviso fecha enquanto o ambiente ainda responde ao anterior.
        for pedido in ("testar", "marcar", "quadro", "branca", "contagem", "borrao") * 3:
            self.fazer("--fazer", pedido)
        time.sleep(.5)
        self.foto("nada-marcado")
        self.assertIsNone(self.app.poll())
        self.fazer("--fazer", "preta")  # o resto continua funcionando
        self.ate(self.camada, "tela preta")
        self.assertEqual(self.foto("preta-sem-efeitos", seta=False)(640, 100), (0, 0, 0))
        self.fazer("--fazer", "preta")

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
            self.assertEqual(list(itens), [
                "Abrir a janela", "Tela preta", "Marca-texto", "Quadro branco", "Tela branca",
                "Contagem da pausa", "Borrão de privacidade", "Iniciar o tempo (20 min)", "Encerrar"])
            self.clicar(nome, itens["Tela branca"])
            self.ate(self.camada, "tela branca pelo menu")
            self.ate(lambda: any(n.startswith("Sair: ") for n in self.menu(nome)), "menu mudar")
            self.clicar(nome, itens["Tela branca"])
            self.ate(lambda: not self.camada(), "sair da tela branca")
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
        self.preparar(desativados="marcar quadro branca contagem borrao")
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

    def test_7_liga_e_desliga_em_rajada(self):
        """Fechar um efeito no instante em que ele abre não pode derrubar o aplicativo."""
        self.preparar(pausa=1)
        for pedido in ("branca", "marcar", "quadro", "contagem", "borrao", "preta", "testar") * 3:
            self.fazer("--fazer", pedido)
            self.fazer("--fazer", pedido)
        time.sleep(.5)
        self.assertIsNone(self.app.poll())

    def test_8_abas(self):
        self.preparar(efeito=0)
        self.fazer()
        self.ate(lambda: any(j["app_id"] == NOSSO for j in self.niri("windows")), "janela")
        self.focar(NOSSO)
        fotos = [self.foto("aba-apresentar")]
        for x, nome in ((640, "efeitos"), (760, "aparelho")):
            # Parada, a sessão aninhada junta os movimentos e perde o clique: insiste.
            for _ in range(5):
                self.ponteiro(x, 30)
                self.foto("aba-" + nome)
                self.botao()
                nova = self.foto("aba-" + nome)
                if nova(x - 50, 40) != (255, 255, 255):
                    break
            fotos.append(nova)
        pontos = [(x, y) for x in range(360, 920, 7) for y in range(60, 720, 7)]
        for a, b in ((0, 1), (1, 2)):
            self.assertGreater(sum(fotos[a](*p) != fotos[b](*p) for p in pontos), 300)
        # O atalho tem de apontar para um arquivo que continue existindo, também no AppImage.
        atalho = os.path.join(self.amb["XDG_CONFIG_HOME"], "autostart", NOSSO + ".desktop")
        self.ponteiro(882, 279)
        self.botao()
        self.ate(lambda: os.path.exists(atalho), "atalho de abrir junto")
        with open(atalho, encoding="utf-8") as f:
            self.assertIn(f'Exec="{os.path.realpath(APP)}" --fundo\n', f.read())
        self.foto("abrir-junto")
        self.botao()
        self.ate(lambda: not os.path.exists(atalho), "atalho sair")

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
