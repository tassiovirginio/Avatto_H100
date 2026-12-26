"""Abre a versão de Windows no Wine, numa tela só dela, com um H100 simulado.

Não é um Windows de verdade: confere o programa, não o Windows nem o receptor.
Precisa de Xvfb, picom, xdotool, wine e Pillow, e destes caminhos:
H100_EXE e H100_SLIDES, os executáveis; H100_MODELO, uma pasta do Wine já preparada, que é copiada.
H100_FOTOS=/pasta guarda capturas.
"""

import ctypes
import json
import os
import shutil
import subprocess
import tempfile
import time
import unittest

from PIL import ImageGrab

EXE, SLIDES, MODELO = (os.environ.get(n) for n in ("H100_EXE", "H100_SLIDES", "H100_MODELO"))
NOSSA, EFEITOS = "H100Apresentador", "H100ApresentadorEfeitos"
DEIXA_PASSAR = 0x20
TODOS = "holofote lupa laser faixa rastro tinta caixa desfoque anel cortina marcar quadro branca contagem borrao"


@unittest.skipUnless(EXE and SLIDES and MODELO, "precisa de H100_EXE, H100_SLIDES e H100_MODELO")
class Windows(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.casa = tempfile.mkdtemp(prefix="h100-", dir=os.path.dirname(MODELO))  # no mesmo disco: copia rápido
        cls.procs = []
        cls.addClassCleanup(cls.arrumar)
        cls.fotos = os.environ.get("H100_FOTOS") or cls.casa
        os.makedirs(cls.fotos, exist_ok=True)
        cls.wine = os.path.join(cls.casa, "wine")
        cls.c = os.path.join(cls.wine, "drive_c")
        os.makedirs(cls.c)
        for n in os.listdir(MODELO):
            if n != "drive_c":
                subprocess.run(["cp", "-a", os.path.join(MODELO, n), cls.wine], check=True)
        for n in os.listdir(os.path.join(MODELO, "drive_c")):
            como = "-al" if n == "windows" else "-a"
            subprocess.run(["cp", como, os.path.join(MODELO, "drive_c", n), cls.c], check=True)
        shutil.copy(EXE, os.path.join(cls.c, "h100.exe"))
        shutil.copy(SLIDES, os.path.join(cls.c, "slides.exe"))
        le, escreve = os.pipe()
        cls.abrir("Xvfb", "-displayfd", str(escreve), "-screen", "0", "1280x720x24", passar=[escreve])
        os.close(escreve)
        with os.fdopen(le) as f:
            tela = ":" + f.readline().strip()
        cls.amb = {k: v for k, v in os.environ.items() if k not in ("WAYLAND_DISPLAY", "XAUTHORITY")}
        cls.amb.update(DISPLAY=tela, WINEPREFIX=cls.wine)
        cls.abrir("picom", "--backend", "xrender", "--config", "/dev/null")
        cls.abrir("wine", r"c:\slides.exe", "slides", r"c:\teclas")
        cls.ate(lambda: cls.frente() == "TesteSlides", "slides", 40)
        usuario = next(n for n in os.listdir(os.path.join(cls.c, "users")) if n != "Public")
        cls.pasta = os.path.join(cls.c, "users", usuario, "AppData/Roaming/h100-apresentador")

    @classmethod
    def abrir(cls, *cmd, passar=()):
        with open(os.path.join(cls.casa, cmd[0] + ".log"), "a") as log:
            p = subprocess.Popen(cmd, env=getattr(cls, "amb", None), stdout=log, stderr=log, pass_fds=passar,
                                 start_new_session=True)
        cls.procs.append(p)
        return p

    @classmethod
    def arrumar(cls):
        if hasattr(cls, "amb"):
            subprocess.run(["wineserver", "-k"], env=cls.amb, timeout=20)
        for p in reversed(cls.procs):
            p.terminate()
            p.wait(10)
        if os.environ.get("H100_FOTOS"):
            for n in os.listdir(cls.casa):
                if n.endswith(".log"):
                    shutil.copy(os.path.join(cls.casa, n), cls.fotos)
        shutil.rmtree(cls.casa, ignore_errors=True)

    @staticmethod
    def ate(cond, o_que, limite=10):
        fim = time.monotonic() + limite
        while time.monotonic() < fim:
            if cond():
                return
            time.sleep(.05)
        raise AssertionError(f"tempo esgotado esperando: {o_que}")

    @classmethod
    def rodar(cls, *cmd):
        # Num arquivo: os serviços do Wine herdariam um cano e o deixariam aberto para sempre.
        with tempfile.TemporaryFile(dir=cls.casa) as saida:
            r = subprocess.run(cmd, env=cls.amb, stdout=saida, stderr=saida, timeout=10)
            saida.seek(0)
            texto = saida.read().decode(errors="replace")
        assert r.returncode == 0, (cmd, r, texto)
        return texto

    @classmethod
    def janelas(cls):
        """Classe, na frente, estilo e lugar das janelas à vista, da mais alta para a mais baixa."""
        achadas = []
        for linha in cls.rodar("wine", r"c:\slides.exe", "janelas").splitlines():
            classe, vista, frente, estilo, lugar = linha.split("\t")
            if vista == "1":
                achadas.append((classe, frente == "1", int(estilo), tuple(map(int, lugar.split()))))
        return achadas

    @classmethod
    def frente(cls):
        return next((c for c, frente, _, _ in cls.janelas() if frente), None)

    def aberta(self, classe):
        return any(j[0] == classe for j in self.janelas())

    def camada(self):
        return any(j[0] == EFEITOS and j[3][2] - j[3][0] == 1280 for j in self.janelas())

    def x(self, *cmd):
        self.rodar("xdotool", *map(str, cmd))

    def ponteiro(self, x, y):
        self.x("mousemove", x + 1, y, "mousemove", x, y)
        time.sleep(.1)

    def botao(self, qual=1):
        self.x("mousedown", qual, "sleep", .03, "mouseup", qual)
        time.sleep(.1)

    def clicar(self, x, y):
        self.ponteiro(x, y)
        self.botao()

    def arrastar(self, *pontos):
        """Aperta no primeiro ponto, passa pelos outros e solta no último."""
        self.ponteiro(*pontos[0])
        passos = ["mousedown", 1]
        for (ax, ay), (bx, by) in zip(pontos, pontos[1:]):
            for i in range(1, 9):
                passos += ["mousemove", ax + (bx - ax) * i // 8, ay + (by - ay) * i // 8, "sleep", .015]
        self.x(*passos, "mouseup", 1)

    def agora(self, nome):
        i = ImageGrab.grab(xdisplay=self.amb["DISPLAY"]).convert("RGB")
        i.save(os.path.join(self.fotos, nome + ".png"))
        return lambda x, y: i.getpixel((x, y))

    def foto(self, nome):
        time.sleep(.35)
        return self.agora(nome)

    def bordas(self, cor, area=(240, 180, 420, 280)):
        """Quantas passagens bruscas de claro para escuro: é o que torna a letra legível."""
        x0, y0, x1, y1 = area
        return sum(abs(cor(x, y)[1] - cor(x + 1, y)[1]) > 90 for x in range(x0, x1) for y in range(y0, y1))

    def claro(self, cor):
        self.assertGreater(min(cor), 250)

    def igual(self, a, b):
        """Os efeitos que seguram o mouse escurecem tudo em 1 de 255, senão o clique atravessaria."""
        self.assertLessEqual(max(abs(i - k) for i, k in zip(a, b)), 1, (a, b))

    def app(self, *opcoes):
        return self.abrir("wine", r"c:\h100.exe", *opcoes)

    def fazer(self, *opcoes):
        self.rodar("wine", r"c:\h100.exe", *opcoes)

    def focar(self, classe):
        self.rodar("wine", r"c:\slides.exe", "focar", classe)
        self.ate(lambda: self.frente() == classe, classe)

    def lidas(self):
        with open(os.path.join(self.c, "teclas"), encoding="utf-8") as f:
            return f.read().split()

    def guardado(self):
        with open(os.path.join(self.pasta, "config.json"), encoding="utf-8") as f:
            return json.load(f)

    def comecar(self, *opcoes, **prefs):
        """Abre o aplicativo com estas preferências, sem janela; devolve o slide limpo."""
        os.makedirs(self.pasta, exist_ok=True)
        with open(os.path.join(self.pasta, "config.json"), "w") as f:
            json.dump(prefs, f)
        self.programa = self.app("--simular", "--fundo", *opcoes)
        self.addCleanup(self.encerrar)
        time.sleep(1)
        self.ponteiro(900, 500)
        self.assertEqual(self.frente(), "TesteSlides", "abrir em segundo plano não tira o foco")
        limpa = self.foto("slides")
        self.assertGreater(self.bordas(limpa), 100)
        return limpa

    def encerrar(self):
        self.fazer("--fazer", "encerrar")
        self.programa.wait(10)

    def abrir_janela(self):
        self.fazer()
        self.ate(lambda: self.frente() == NOSSA, "janela")
        time.sleep(.3)

    def experimentar(self, qual="testar"):
        self.fazer("--fazer", qual)
        self.ate(self.camada, "efeito na tela", 3)

    def sumir(self, limite=10):
        self.ate(lambda: not self.camada(), "efeito sumir", limite)

    def tem_seta(self):
        """Se o ponteiro da tela tem algum ponto visível."""
        class Imagem(ctypes.Structure):
            _fields_ = [("x", ctypes.c_short), ("y", ctypes.c_short), ("w", ctypes.c_ushort), ("h", ctypes.c_ushort),
                        ("cx", ctypes.c_ushort), ("cy", ctypes.c_ushort), ("serie", ctypes.c_ulong),
                        ("pontos", ctypes.POINTER(ctypes.c_ulong))]
        x, fixes = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXfixes.so.3")
        x.XOpenDisplay.restype = ctypes.c_void_p
        fixes.XFixesGetCursorImage.restype = ctypes.POINTER(Imagem)
        d = ctypes.c_void_p(x.XOpenDisplay(self.amb["DISPLAY"].encode()))
        a, b = ctypes.c_int(), ctypes.c_int()
        fixes.XFixesQueryExtension(d, ctypes.byref(a), ctypes.byref(b))
        i = fixes.XFixesGetCursorImage(d).contents
        ve = any(i.pontos[n] >> 24 & 0xFF for n in range(i.w * i.h))
        x.XCloseDisplay(d)
        return ve

    # Janela e teclas

    def test_janela_e_teclas(self):
        """Com o foco no aplicativo, a tecla tem de ir para os slides."""
        self.comecar()
        self.abrir_janela()
        self.foto("janela")
        esperadas = []
        for pedido, tecla in (("proximo", "Page_Down"), ("anterior", "Page_Up"), ("iniciar", "F5"), ("sair", "Escape")):
            self.focar(NOSSA)
            time.sleep(.3)
            self.fazer("--fazer", pedido)
            esperadas.append(tecla)
            self.ate(lambda: len(self.lidas()) >= len(esperadas), pedido)
            self.assertEqual(self.frente(), "TesteSlides")
        time.sleep(.3)
        self.assertEqual(self.lidas(), esperadas)

    def test_botoes_do_aparelho_simulado(self):
        """Clica de verdade nos botões da janela: o efeito abre, cresce e fecha."""
        self.comecar(efeito=0, tamanho=20)
        self.abrir_janela()
        self.clicar(450, 555)  # "Segurar círculo"
        self.ate(self.camada, "efeito na tela")
        self.foto("segurar")
        self.encerrar()
        self.sumir()
        self.comecar(efeito=0, tamanho=20)
        self.abrir_janela()
        for _ in range(2):
            self.clicar(450, 601)  # "Aumentar"
        self.clicar(640, 225 + 54)  # "Sair (Esc)"
        self.ate(lambda: self.lidas()[-1:] == ["Escape"], "tecla pelo botão")
        self.ate(lambda: self.guardado().get("tamanho", 20) > 20, "guardar o tamanho")

    def test_janela_arrasta_fecha_e_teclado(self):
        self.comecar()
        self.abrir_janela()
        lugar = lambda: next(j[3] for j in self.janelas() if j[0] == NOSSA)  # noqa: E731
        antes = lugar()
        self.arrastar((400, 34), (300, 44))
        self.ate(lambda: lugar()[0] != antes[0], "janela andar")
        self.assertEqual((lugar()[0] - antes[0], lugar()[1] - antes[1]), (-100, 10))
        antes = self.foto("antes-do-teclado")
        self.x("key", "Tab", "key", "Tab", "key", "space")
        depois = self.foto("teclado")
        self.assertTrue(any(antes(x, y) != depois(x, y) for x in range(250, 830, 5) for y in range(80, 700, 5)))
        self.focar(NOSSA)
        self.clicar(810, 44)  # X
        self.ate(lambda: not self.aberta(NOSSA), "fechar")
        self.assertIsNone(self.programa.poll(), "continua atendendo o passador")
        self.abrir_janela()
        self.assertEqual(sum(j[0] == NOSSA for j in self.janelas()), 1)

    def test_um_programa_so(self):
        self.comecar()
        outro = self.app("--simular")
        self.assertEqual(outro.wait(10), 0)
        self.ate(lambda: self.aberta(NOSSA), "o que já estava aberto mostra a janela")
        self.assertIsNone(self.programa.poll())
        # Quem trava não impede o próximo de abrir.
        self.fazer("--fazer", "preta")
        self.ate(self.camada, "tela preta")
        self.fazer("--fazer", "encerrar")
        self.assertEqual(self.programa.wait(10), 0)
        self.assertFalse(self.camada())
        self.comecar()

    # Efeitos do ponteiro

    def test_holofote(self):
        limpa = self.comecar(efeito=0)
        self.ponteiro(330, 230)
        self.experimentar()  # o ponteiro está parado: a posição tem de vir mesmo assim
        self.assertEqual(self.frente(), "TesteSlides", "o efeito não tira o foco")
        cor = self.foto("holofote")
        self.claro(cor(330, 262))
        self.assertGreater(self.bordas(cor, (290, 190, 370, 270)), 50)
        self.assertLess(max(cor(1000, 600)), 100)
        self.ponteiro(900, 500)
        cor = self.foto("holofote-andou")
        self.claro(cor(900, 550))
        self.assertLess(max(cor(330, 262)), 100)
        self.sumir()
        self.assertEqual(self.foto("depois")(1000, 600), limpa(1000, 600))

    def test_lupa(self):
        antes = self.comecar(efeito=1, zoom=2)
        self.ponteiro(330, 230)
        self.experimentar()
        lupa = self.foto("lupa")
        self.claro(lupa(1000, 600))
        # Cada ponto da lente mostra o que está na metade da distância até o centro.
        # Conta à parte onde há letras: o fundo branco sozinho passaria sempre.
        iguais, total = {True: 0, False: 0}, {True: 0, False: 0}
        for x in range(240, 420, 2):
            for y in range(140, 320, 2):
                a, b = lupa(x, y), antes(330 + (x - 330) // 2, 230 + (y - 230) // 2)
                letra = min(b) < 120
                total[letra] += 1
                iguais[letra] += max(abs(i - k) for i, k in zip(a, b)) < 110
        self.assertGreater(total[True], 200)
        self.assertGreater(iguais[True] / total[True], .85)
        self.assertGreater(iguais[False] / total[False], .95)
        self.sumir()

    def test_laser_e_tecla_durante_o_efeito(self):
        self.comecar(efeito=2, cor="#00d020")
        self.experimentar()
        r, g, b = self.foto("laser")(903, 503)
        self.assertGreater(g, 180)
        self.assertLess(max(r, b), 150)
        antes = len(self.lidas())
        self.fazer("--fazer", "anterior")
        self.ate(lambda: self.lidas()[antes:] == ["Page_Up"], "tecla nos slides")
        self.sumir()

    def test_seta_some_no_efeito(self):
        for mostrar in (False, True):
            for efeito in (0, 1, 2):
                with self.subTest(mostrar=mostrar, efeito=efeito):
                    self.comecar(efeito=efeito, mostrar_seta=mostrar)
                    self.assertTrue(self.tem_seta(), "sem efeito a seta aparece")
                    self.experimentar()
                    time.sleep(.2)
                    self.assertEqual(self.tem_seta(), mostrar)
                    self.sumir()
                    self.ponteiro(910, 510)
                    self.assertTrue(self.tem_seta(), "a seta volta")
                    self.encerrar()

    def test_faixa(self):
        self.comecar(efeito=3)
        self.ponteiro(330, 230)
        self.experimentar()
        cor = self.foto("faixa")
        for x in (20, 640, 1260):
            self.claro(cor(x, 255))
        self.assertLess(max(cor(1000, 600)), 100)
        self.assertLess(max(cor(330, 60)), 100)
        self.ponteiro(330, 600)  # acompanha a altura
        cor = self.foto("faixa-desceu")
        self.claro(cor(1000, 600))
        self.assertLess(max(cor(1260, 255)), 100)
        self.sumir()

    def test_laser_com_rastro(self):
        limpa = self.comecar(efeito=4, cor="#ff0000", velocidade=50)
        self.experimentar()
        self.ponteiro(700, 600)
        passos = []
        for x in range(700, 1001, 20):
            passos += ["mousemove", x, 600, "sleep", .012]
        self.x(*passos)
        cor = self.agora("rastro")  # logo, antes de a cauda sumir
        cauda = [cor(x, 600)[1] for x in range(780, 961, 20)]
        self.assertLess(max(cauda[3:]), 250)
        self.assertGreater(cauda[0], cauda[-1], "a cauda clareia para trás")
        time.sleep(.8)
        cor = self.foto("rastro-sumiu")
        self.igual(cor(840, 600), limpa(840, 600))
        self.assertLess(cor(1003, 603)[1], 150)  # o ponto continua
        self.sumir()

    def test_tinta_que_some(self):
        limpa = self.comecar(efeito=5, cor="#ff0000")
        self.experimentar()
        self.arrastar((700, 600), (1000, 600))
        cor = self.foto("tinta")
        self.assertGreater(cor(850, 600)[0], 200)
        self.assertLess(cor(850, 600)[1], 60)
        self.sumir(12)
        self.assertEqual(self.foto("tinta-sumiu")(850, 600), limpa(850, 600))
        self.assertFalse([t for t in self.lidas() if "clique" in t], "riscar não clica no slide")

    def test_caixa(self):
        self.comecar(efeito=6)
        self.experimentar()
        cor = self.foto("caixa")
        self.claro(cor(900, 500))
        self.claro(cor(1000, 450))  # canto que um círculo não alcança
        self.assertLess(max(cor(900, 680)), 100)
        self.assertLess(max(cor(330, 262)), 100)
        self.sumir()

    def test_desfoque(self):
        limpa = self.comecar(efeito=7)
        self.experimentar()
        fora = self.foto("desfoque")
        self.assertEqual(self.bordas(fora), 0, "o texto em volta fica ilegível")
        self.claro(fora(900, 500))
        self.ponteiro(330, 230)
        dentro = self.foto("desfoque-no-texto")
        meio = (290, 190, 370, 270)
        self.assertGreater(self.bordas(limpa, meio), 50)
        self.assertEqual(self.bordas(dentro, meio), self.bordas(limpa, meio))
        self.sumir()

    def test_anel(self):
        limpa = self.comecar(efeito=8, cor="#ff0000", tamanho=40)
        self.experimentar()
        time.sleep(1.2)  # a onda passa
        cor = self.foto("anel")
        vermelhos = [x for x in range(900, 1100) if cor(x, 500)[0] > 200 and cor(x, 500)[1] < 80]
        self.assertTrue(vermelhos, "o anel aparece")
        self.assertLess(vermelhos[-1] - vermelhos[0], 12, "é um aro, não um disco")
        for ponto in ((900, 500), (1200, 600), (330, 262), (250, 200)):
            self.igual(cor(*ponto), limpa(*ponto))
        self.sumir()

    def test_cortina(self):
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
        self.sumir()

    # Efeitos de tela

    def test_marca_texto(self):
        limpa = self.comecar(cor="#ffd000")
        self.experimentar("marcar")
        self.arrastar((240, 230), (420, 230))
        self.arrastar((700, 600), (1000, 600))
        cor = self.foto("marca-texto")
        r, g, b = cor(850, 600)
        self.assertGreater(min(r, g), 180)
        self.assertLess(b, 200)
        self.assertGreater(self.bordas(cor), 50, "o texto continua legível")
        self.assertFalse([t for t in self.lidas() if "clique" in t])
        self.botao(3)  # guarda a caneta; o grifo fica
        cor = self.foto("marca-texto-ficou")
        self.assertEqual(cor(850, 600), (r, g, b))
        self.assertTrue(self.camada())
        # Com o grifo na tela o mouse atravessa, também em cima dele.
        for ponto in ((850, 600), (1100, 300)):
            self.clicar(*ponto)
            self.ate(lambda: self.lidas()[-1:] == [f"clique-{ponto[0]}-{ponto[1]}"], "clique no slide")
        self.assertTrue(self.tem_seta())
        self.fazer("--fazer", "limpar")
        self.sumir()
        self.assertEqual(self.foto("limpo")(850, 600), limpa(850, 600))

    def test_quadro_branco(self):
        limpa = self.comecar(cor="#0000ff")
        self.experimentar("quadro")
        vazio = self.foto("quadro-vazio")
        self.assertEqual(self.bordas(vazio), 0, "o slide não aparece")
        self.assertGreater(min(vazio(x, y)[0] for x in range(300, 400) for y in range(300, 400)), 200)
        self.arrastar((500, 200), (700, 400), (900, 200))
        self.assertLess(self.foto("quadro")(600, 300)[0], 60)
        self.botao(3)
        self.sumir()
        self.assertEqual(self.foto("voltou")(600, 300), limpa(600, 300))
        self.experimentar("quadro")
        self.assertLess(self.foto("quadro-de-novo")(600, 300)[0], 60)
        self.botao(2)
        self.assertGreater(self.foto("quadro-limpo")(600, 300)[0], 200)
        self.fazer("--fazer", "quadro")
        self.sumir()

    def test_telas_inteiras(self):
        self.comecar(pausa=1)
        for pedido, certa in (("preta", (0, 0, 0)), ("branca", (255, 255, 255))):
            self.experimentar(pedido)
            cor = self.foto(pedido)
            self.assertEqual({cor(x, y) for x in range(5, 1280, 90) for y in range(5, 720, 90)}, {certa})
            self.clicar(600, 400)
            self.sumir()
        self.experimentar("contagem")
        a = self.foto("contagem")
        time.sleep(1.5)
        b = self.foto("contagem-andou")
        self.assertGreater(sum(a(x, y) != b(x, y) for x in range(200, 1080, 5) for y in range(150, 570, 5)), 20)
        self.botao()
        self.sumir()
        self.assertFalse([t for t in self.lidas() if "clique" in t], "o clique de sair não chega ao slide")

    def test_borrao(self):
        """O que foi escondido não pode aparecer nem na lupa, que fotografa a tela."""
        self.comecar(efeito=1, zoom=2)
        self.experimentar("borrao")
        self.arrastar((200, 150), (460, 310))
        self.botao(3)
        cor = self.foto("borrao")
        self.assertEqual(self.bordas(cor, (205, 155, 455, 305)), 0)
        self.assertTrue(self.camada())
        self.ponteiro(330, 230)
        self.fazer("--fazer", "testar")
        cor = self.foto("borrao-lupa")
        self.assertLess(min(cor(330 + 135 + d, 230)[0] for d in range(-6, 7)), 200, "a lente")
        self.assertEqual(self.bordas(cor, (250, 150, 410, 310)), 0)
        time.sleep(5)
        cor = self.foto("borrao-depois")
        self.assertEqual(self.bordas(cor, (205, 155, 455, 305)), 0)
        self.fazer("--fazer", "limpar")
        self.sumir()

    # Preferências, ícone e fim

    def test_caixas_de_marcar(self):
        """Clica de verdade nas caixinhas: só o que ficou marcado entra no clique duplo."""
        self.comecar(efeito=0)
        self.abrir_janela()
        self.clicar(640, 34)
        time.sleep(.3)
        self.foto("caixas-antes")
        coluna, linha = (383, 667), (354, 400, 446, 492, 538)
        for i in range(10):
            if i not in (2, 8):  # ficam o laser e o anel
                self.clicar(coluna[i % 2], linha[i // 2])
        self.foto("caixas")
        self.ate(lambda: self.guardado().get("desativados") == "holofote lupa faixa rastro tinta caixa desfoque cortina",
                 "guardar")
        self.clicar(520, 34)
        time.sleep(.3)
        vistos = [self.guardado()["efeito"]]
        for _ in range(3):
            self.clicar(829, 555)  # "Clique duplo"
            self.ate(lambda: self.guardado()["efeito"] != vistos[-1], "trocar de efeito")
            vistos.append(self.guardado()["efeito"])
            time.sleep(.5)
        self.assertEqual(sorted(set(vistos)), [2, 8])
        self.assertEqual(vistos[0], vistos[2])

    def test_nada_marcado(self):
        self.comecar(desativados=TODOS)
        for pedido in ("testar", "marcar", "quadro", "branca", "contagem", "borrao") * 2:
            self.fazer("--fazer", pedido)
        self.foto("nada-marcado")
        self.assertFalse(self.camada())
        self.assertIsNone(self.programa.poll())
        self.experimentar("preta")  # o resto continua funcionando
        self.assertEqual(self.foto("preta-sem-efeitos")(640, 100), (0, 0, 0))

    def test_travou_limpa_a_tela(self):
        self.comecar()
        self.experimentar("preta")
        self.rodar("wine", "taskkill", "/f", "/im", "h100.exe")
        self.sumir()
        self.comecar()

    def test_icone_perto_do_relogio(self):
        """Clica no ícone de verdade, na bandeja que o Wine mostra, e em itens do menu."""
        self.comecar(minutos=20)
        self.rodar("wine", r"c:\slides.exe", "subir", "Shell_TrayWnd")
        antes = self.foto("bandeja")
        self.assertGreater(antes(6, 39)[2], 150, "o quadro azul")
        self.claro(antes(13, 39))

        def menu(item=None):
            self.clicar_no_icone(3)
            self.ate(lambda: self.aberta("#32768"), "menu")
            self.foto("menu")
            _, _, _, (x0, y0, _, y1) = next(j for j in self.janelas() if j[0] == "#32768")
            if item is None:
                self.x("key", "Escape")
            else:
                self.clicar(x0 + 30, y0 + 3 + int((y1 - y0 - 6) / 9.5 * (item + .5)))
            self.ate(lambda: not self.aberta("#32768"), "menu fechar")
        menu()
        self.ate(lambda: self.frente() == "TesteSlides", "o foco volta para os slides")
        menu(1)
        self.ate(self.camada, "tela preta pelo menu")
        self.assertEqual(self.frente(), "TesteSlides")
        self.clicar(600, 400)
        self.sumir()
        menu(3)
        self.ate(self.camada, "quadro pelo menu")
        self.botao(3)
        self.sumir()
        self.clicar_no_icone(1)
        self.ate(lambda: self.frente() == NOSSA, "o clique abre a janela")
        self.x("mousemove", 640, 60)
        menu(8.5)  # depois da linha, que tem meia altura
        self.assertEqual(self.programa.wait(10), 0, "encerrar pelo menu")
        # O Wine sem barra de tarefas não apaga o desenho do último ícone que saiu. Por isso a
        # prova é abrir de novo: um ícone esquecido deixaria dois, lado a lado.
        self.comecar()
        self.rodar("wine", r"c:\slides.exe", "subir", "Shell_TrayWnd")
        depois = self.foto("um-icone-so")
        self.assertGreater(depois(6, 39)[2], 150)
        for x in range(24, 60):
            self.claro(depois(x, 39))

    def clicar_no_icone(self, botao):
        self.rodar("wine", r"c:\slides.exe", "subir", "Shell_TrayWnd")
        self.ponteiro(13, 39)
        self.botao(botao)


if __name__ == "__main__":
    unittest.main()
