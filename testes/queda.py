#!/usr/bin/env python3
"""Testes do motor do Gurim Files. Roda SÓ na VM descartável, como root (cria discos em arquivo).
  queda.py uso        copiar, mover, conflitos, atalhos e nomes difíceis em vários tipos de disco
  queda.py processo   mata o processo em cada etapa e depois continua a operação
  queda.py energia    grava todas as escritas do disco e monta o estado de uma queda em cada ponto
Arquivos todos falsos, criados aqui."""
import hashlib, os, random, re, shutil, stat, struct, subprocess, sys, time
B = os.environ.get("PROVA", "/obra/target/debug/examples/prova"); W = "/srv/queda"; falhas = 0; ok = 0
def sh(c, **k): return subprocess.run(c, shell=True, text=True, capture_output=True, **k)
def ex(c):
    r = sh(c)
    if r.returncode: sys.exit(f"preparo falhou: {c}\n{r.stdout}{r.stderr}")
    return r.stdout
def prova(*a, falha=None, estado=W + "/estado"):
    if os.environ.get("CONTROLE"):        # o cp e o rm comuns: o teste de energia tem que reprovar
        return subprocess.run(["bash", "-c", 'cp -a "$1" "$2"/ && { [ "$0" = copiar ] || rm -rf "$1"; }', a[0], a[2], a[3]], capture_output=True, text=True)
    e = dict(os.environ, XDG_STATE_HOME=estado)
    if falha: e["GURIM_FALHA"] = falha
    return subprocess.run([B, *map(os.fsencode, a)], env=e, capture_output=True, text=True, errors="replace")
def certo(c, t):
    global falhas, ok
    if c: ok += 1
    else: falhas += 1; print("  FALHOU:", t, flush=True)
def h(p):
    with open(p, "rb") as f: return hashlib.file_digest(f, "sha256").hexdigest()
def arvore(d):
    r = {}
    for p, ds, fs in os.walk(os.fsencode(d)):
        for n in ds + fs:
            c = os.path.join(p, n); k = os.path.relpath(c, os.fsencode(d))
            r[k] = ("a", os.readlink(c)) if os.path.islink(c) else ("d",) if os.path.isdir(c) else ("f", h(c)) if os.path.isfile(c) else ("?",)
    return r
def encher(d, n=30, grande=9, semente=1):
    rnd = random.Random(semente); os.makedirs(d + "/sub/fundo", exist_ok=True)
    for i in range(n):
        with open(f"{d}/{['', 'sub/', 'sub/fundo/'][i % 3]}arquivo {i}.dat", "wb") as f: f.write(rnd.randbytes(rnd.choice([0, 1, 700, 4096, 60000, 300000])))
    with open(d + "/sub/grande.bin", "wb") as f:
        for _ in range(grande): f.write(rnd.randbytes(1 << 20))
MK = {"ext4": "mkfs.ext4 -qF", "btrfs": "mkfs.btrfs -qf", "vfat": "mkfs.vfat -F32", "exfat": "mkfs.exfat -q", "ntfs-3g": "mkfs.ntfs -qFf", "tmpfs": ""}
def montar(dev, tipo, onde):
    os.makedirs(onde, exist_ok=True); o = "-o iocharset=utf8" if tipo in ("vfat", "exfat") else ""
    return sh(f"mount -t {tipo} {o} {dev} {onde}")
def disco(nome, tipo, mb=400):
    m = f"{W}/{nome}"; sh(f"umount -l {m}")
    if tipo == "tmpfs": os.makedirs(m, exist_ok=True); ex(f"mount -t tmpfs tmpfs {m}"); return m
    ex(f"rm -f {m}.img; truncate -s {mb}M {m}.img; {MK[tipo]} {m}.img"); os.makedirs(m, exist_ok=True)
    r = sh(f"mount -t {tipo} -o loop{',iocharset=utf8' if tipo in ('vfat','exfat','ntfs3') else ''} {m}.img {m}")
    if r.returncode: print("  sem suporte:", tipo, r.stderr.strip()); return None
    return m
def sobras(d): return [f for p, _, fs in os.walk(d) for f in fs if f.startswith(".gurim-files-")]
def diarios(): 
    d = W + "/estado/gurim-files/diario"; return os.listdir(d) if os.path.isdir(d) else []

def uso():
    for a, b in [("ext4", "ext4"), ("ext4", "btrfs"), ("btrfs", "ext4"), ("btrfs", "="), ("ext4", "="), ("ext4", "vfat"), ("ext4", "exfat"), ("ext4", "ntfs-3g"), ("vfat", "="), ("exfat", "="), ("ntfs-3g", "="), ("tmpfs", "ext4")]:
        print(f"== {a} -> {b}", flush=True); o = disco("o", a); d = o if b == "=" else disco("d", b)
        if not o or not d: continue
        posix = a in ("ext4", "btrfs", "tmpfs") and b in ("ext4", "btrfs", "=") and a not in ("vfat",)
        encher(o + "/Pasta Ação"); os.makedirs(d + "/dest"); antes = arvore(o + "/Pasta Ação")
        if posix:
            os.symlink("arquivo 0.dat", o + "/Pasta Ação/atalho"); os.symlink("/nao/existe", o + "/Pasta Ação/quebrado")
            open(os.fsencode(o + "/Pasta Ação/") + b"byte\xff\n.txt", "w").write("x"); os.chmod(o + "/Pasta Ação/arquivo 0.dat", 0o4755)
            os.setxattr(o + "/Pasta Ação/arquivo 1.dat".replace("arquivo 1", "sub/arquivo 1"), "user.xdg.tags", b"Prontas") if a != "tmpfs" else 0
            os.mkfifo(o + "/Pasta Ação/cano"); antes = arvore(o + "/Pasta Ação"); antes.pop(b"cano", None)
            with open(o + "/Pasta Ação/furos.img", "wb") as f: f.truncate(200 << 20); f.seek(100 << 20); f.write(b"meio")
            antes[b"furos.img"] = ("f", h(o + "/Pasta Ação/furos.img"))
        os.utime(o + "/Pasta Ação/sub", (1e9, 1e9)); os.utime(o + "/Pasta Ação/arquivo 0.dat", (1e9, 1e9))
        r = prova("copiar", "pular", o + "/Pasta Ação", d + "/dest"); c = d + "/dest/Pasta Ação"
        certo(arvore(c) == antes, f"cópia igual {r.stdout} {r.stderr[:400]}"); certo((r.returncode == 1) == posix, "o cano vira aviso, o resto segue " + r.stderr[:300])
        certo(int(os.stat(c + "/sub").st_mtime) == int(1e9) and int(os.stat(c + "/arquivo 0.dat").st_mtime) == int(1e9), "datas preservadas")
        if posix:
            certo(stat.S_IMODE(os.stat(c + "/arquivo 0.dat").st_mode) == 0o755, "setuid não passa para a cópia")
            certo(os.stat(c + "/furos.img").st_blocks * 512 < 20 << 20, "arquivo com furos não incha")
            if a != "tmpfs": certo(os.getxattr(c + "/sub/arquivo 1.dat", "user.xdg.tags") == b"Prontas", "etiqueta preservada")
        # repetido: pular não muda nada, os dois cria outro, trocar troca
        open(o + "/x.tar.gz", "w").write("novo"); open(d + "/dest/x.tar.gz", "w").write("velho")
        prova("copiar", "pular", o + "/x.tar.gz", d + "/dest"); certo(open(d + "/dest/x.tar.gz").read() == "velho", "pular")
        prova("copiar", "dois", o + "/x.tar.gz", d + "/dest"); certo(open(d + "/dest/x.tar.gz").read() == "velho" and open(d + "/dest/x (2).tar.gz").read() == "novo", "manter os dois")
        prova("copiar", "trocar", o + "/x.tar.gz", d + "/dest"); certo(open(d + "/dest/x.tar.gz").read() == "novo", "trocar")
        prova("copiar", "pular", d + "/dest/x.tar.gz", d + "/dest"); certo(open(d + "/dest/x (cópia).tar.gz").read() == "novo", "cópia na mesma pasta")
        open(o + "/x.tar.gz", "w").write("mais novo"); prova("mover", "trocar", o + "/x.tar.gz", d + "/dest")
        certo(open(d + "/dest/x.tar.gz").read() == "mais novo" and not os.path.exists(o + "/x.tar.gz"), "mover trocando")
        # pasta sobre arquivo e arquivo sobre pasta nunca substituem
        os.makedirs(o + "/n"); open(o + "/n/k", "w").write("1"); open(d + "/dest/n", "w").write("sou arquivo"); prova("copiar", "trocar", o + "/n", d + "/dest")
        certo(open(d + "/dest/n").read() == "sou arquivo", "pasta não substitui arquivo")
        # dentro dela mesma
        r = prova("copiar", "pular", o + "/Pasta Ação", o + "/Pasta Ação/sub"); certo("dentro dela mesma" in r.stderr and not os.path.exists(o + "/Pasta Ação/sub/Pasta Ação"), "não entra em si mesma")
        r = prova("mover", "pular", o + "/Pasta Ação", o + "/Pasta Ação/sub"); certo("dentro dela mesma" in r.stderr, "não move para si mesma")
        # mover a pasta inteira
        os.makedirs(d + "/mov"); os.path.exists(o + "/Pasta Ação/cano") and os.remove(o + "/Pasta Ação/cano")
        r = prova("mover", "pular", o + "/Pasta Ação", d + "/mov"); certo(r.returncode == 0 and arvore(d + "/mov/Pasta Ação") == antes and not os.path.exists(o + "/Pasta Ação"), "mover pasta " + r.stderr[:300])
        # juntar pastas ao mover: o que foi pulado fica na origem
        os.makedirs(o + "/J"); os.makedirs(d + "/mov/J"); open(o + "/J/a", "w").write("A1"); open(o + "/J/b", "w").write("B1"); open(d + "/mov/J/a", "w").write("A0")
        prova("mover", "pular", o + "/J", d + "/mov"); certo(open(d + "/mov/J/a").read() == "A0" and open(d + "/mov/J/b").read() == "B1" and open(o + "/J/a").read() == "A1" and not os.path.exists(o + "/J/b"), "juntar com pular")
        if posix:
            # atalhos: nunca seguir para escrever ou apagar
            os.makedirs(o + "/fora"); open(o + "/fora/precioso", "w").write("P"); os.makedirs(o + "/lixo"); os.symlink(o + "/fora", o + "/lixo/at")
            r = prova("apagar", o + "/lixo"); certo(os.path.exists(o + "/fora/precioso") and not os.path.exists(o + "/lixo"), "apagar não segue atalho " + r.stdout)
            os.makedirs(o + "/K/s"); open(o + "/K/s/f", "w").write("1"); os.makedirs(d + "/dest/K"); os.symlink(o + "/fora", d + "/dest/K/s")
            prova("copiar", "trocar", o + "/K", d + "/dest"); certo(os.listdir(o + "/fora") == ["precioso"], "não escreve através de atalho no destino")
            # disco montado dentro da pasta
            os.makedirs(o + "/M/in"); ex(f"mount -t tmpfs tmpfs {o}/M/in"); open(o + "/M/in/v", "w").write("v"); r = prova("apagar", o + "/M"); certo(os.path.exists(o + "/M/in/v"), "apagar não entra em disco montado"); ex(f"umount {o}/M/in")
        certo(not sobras(d) and not sobras(o) and not diarios(), f"sem sobras {sobras(d)} {diarios()}")
    # cheio
    print("== disco cheio"); o = disco("o", "ext4"); d = disco("d", "ext4", 40); encher(o + "/P", grande=60); os.makedirs(d + "/x")
    r = prova("mover", "pular", o + "/P", d + "/x"); certo("Falta espaço" in r.stderr and len(arvore(o + "/P")) == 33 and os.listdir(d + "/x") == [], "recusa antes de começar " + r.stderr)
    d = disco("d", "vfat", 40); a = arvore(o + "/P"); os.makedirs(d + "/x"); sh(f"head -c 20M /dev/zero > {d}/ocupa"); 
    open(o + "/P/furo", "wb").truncate(0)
    d = disco("d", "btrfs", 120); encher(o + "/Q", grande=85); a = arvore(o + "/Q"); r = prova("mover", "pular", o + "/Q", d); b = arvore(o + "/Q")
    certo(all(a[k] == b.get(k) or a[k] == arvore(d + "/Q").get(k) for k in a), "encheu no meio: nada se perdeu " + r.stderr[-200:]); certo(not sobras(d), "sem temporário no disco cheio")
    # arquivo sendo gravado durante a cópia
    print("== original mudando"); o = disco("o", "ext4"); d = disco("d", "ext4"); open(o + "/vivo", "wb").write(os.urandom(120 << 20))
    p = subprocess.Popen(["python3", "-c", f"import os,time\nf=open('{o}/vivo','r+b',0)\nfor i in range(400): f.seek(i*999); f.write(os.urandom(9)); time.sleep(.01)"])
    r = prova("mover", "pular", o + "/vivo", d); p.wait(); certo(os.path.exists(o + "/vivo"), "original que muda não é apagado " + r.stdout + r.stderr)
    if os.path.exists(d + "/vivo"): certo("mudou" in r.stderr, "avisa que mudou")

PONTOS = ["temporario", "bloco", "copiado", "lote", "conferido", "nomeado", "promovido", "gravado", "original", "renomeado"]
def intacto(orig, *lugares):
    """Cada arquivo original existe inteiro em algum lugar, e nenhum nome final guarda conteúdo pela metade."""
    ar = [arvore(l) if os.path.isdir(l) else {} for l in lugares]; ruim = []
    for k, v in orig.items():
        if v[0] == "f" and not any(a.get(k) == v for a in ar): ruim.append(("perdido", k))
    for a in ar:
        for k, v in a.items():
            if v[0] == "f" and k in orig and orig[k] != v: ruim.append(("metade", k))
    return ruim
def processo():
    for a, b in [("ext4", "ext4"), ("ext4", "btrfs"), ("ext4", "vfat"), ("ext4", "exfat"), ("btrfs", "="), ("ext4", "=")]:
        for modo in ("copiar", "mover"):
            n = 0; mortes = 0
            for pt in PONTOS:
                for k in (1, 2, 7, 40):
                    o = disco("o", a, 200); d = o if b == "=" else disco("d", b, 200); encher(o + "/P", n=70, grande=5); os.makedirs(d + "/x"); orig = arvore(o + "/P"); shutil.rmtree(W + "/estado", ignore_errors=True)
                    r = prova(modo, "pular", o + "/P", d + "/x", falha=f"{pt}:{k}"); n += 1
                    if r.returncode != -9:
                        certo(arvore(d + "/x/P") == orig, f"{modo} sem queda {pt}:{k}"); continue
                    mortes += 1; ruim = intacto(orig, o + "/P", d + "/x/P"); certo(not ruim, f"{a}->{b} {modo} {pt}:{k} {ruim[:3]}")
                    if modo == "copiar": certo(arvore(o + "/P") == orig, "original intacto")
                    r = prova("retomar", "pular"); certo(arvore(d + "/x/P") == orig, f"{a}->{b} {modo} {pt}:{k} continuou até o fim {r.stdout}{r.stderr[:200]}")
                    certo(os.listdir(d + "/x") == ["P"] and not sobras(d) and not diarios(), f"sem duplicata nem sobra {pt}:{k}")
                    if modo == "mover": certo(not os.path.exists(o + "/P"), "origem saiu ao terminar")
            print(f"== {a}->{b} {modo}: {n} rodadas, {mortes} mortes", flush=True)

def energia():
    """dm-log-writes registra cada escrita com as marcas de FLUSH/FUA. Queda em um ponto = tudo até o último
    FLUSH, mais um subconjunto qualquer do que veio depois (o cache do disco pode perder ou inverter a ordem)."""
    ex("modprobe dm-log-writes"); rnd = random.Random(int(os.environ.get("SEMENTE", "7"))); S = 512
    for a, b in [("ext4", "ext4"), ("ext4", "btrfs"), ("btrfs", "ext4"), ("ext4", "vfat"), ("ext4", "exfat"), ("vfat", "ext4"), ("exfat", "btrfs")]:
        if os.environ.get("DISCO", a + b) not in a + b: continue
        for modo in ("copiar", "mover", "trocar", "dentro"):     # dentro: mover e substituir no próprio disco de destino
            sh(f"umount -l {W}/lo; umount -l {W}/ld; dmsetup remove po pd; dmsetup remove gl; losetup -D"); shutil.rmtree(W + "/estado", ignore_errors=True)
            MB = 180; ex(f"rm -f {W}/base.img {W}/log.img; truncate -s {2*MB}M {W}/base.img; truncate -s 3G {W}/log.img")
            lb, ll = ex(f"losetup -f --show {W}/base.img").strip(), ex(f"losetup -f --show {W}/log.img").strip(); set_ = MB * 2048
            def partes(dev):
                ex(f"dmsetup create po --table '0 {set_} linear {dev} 0'; dmsetup create pd --table '0 {set_} linear {dev} {set_}'")
            partes(lb); ex(f"{MK[a]} /dev/mapper/po; {MK[b]} /dev/mapper/pd"); lo, ld = W + "/lo", W + "/ld"
            def mnt():
                r1, r2 = montar("/dev/mapper/po", a, lo), montar("/dev/mapper/pd", b, ld); return r1.returncode == 0 and r2.returncode == 0, r1.stderr + r2.stderr
            certo(mnt()[0], "montar"); ob = (ld if modo == "dentro" else lo) + "/O"; dest = ld + "/D"; encher(ob + "/P", n=80, grande=6); os.makedirs(dest); orig = arvore(ob + "/P"); velho = {}
            est = (ld if "fat" in a else lo) + "/estado"; os.makedirs(est)
            if modo == "trocar": encher(dest + "/P", n=80, grande=6, semente=2)
            if modo == "dentro": encher(dest + "/P", n=40, grande=2, semente=2)      # metade substitui, metade só muda de lugar
            if os.path.isdir(dest + "/P"): velho = arvore(dest + "/P")
            ex(f"sync; umount {lo} {ld}; dmsetup remove po pd; cp --sparse=always {W}/base.img {W}/inicio.img")
            tam = 2 * set_; ex(f"dmsetup create gl --table '0 {tam} log-writes {lb} {ll}'"); partes("/dev/mapper/gl"); certo(mnt()[0], "montar com registro")
            r = prova("copiar" if modo == "copiar" else "mover", "trocar", ob + "/P", dest, estado=est); certo(r.returncode == 0 and (os.environ.get("CONTROLE") or arvore(dest + "/P") == orig), "operação " + r.stderr[:300])
            if os.environ.get("CONTROLE"): ex("sync")   # o cp comum só grava quando o sistema quer: registra até lá
            ex("dmsetup message gl 0 mark fim"); ex(f"sync; umount {lo} {ld}; dmsetup remove po pd; dmsetup remove gl")
            # lê o registro
            es = []
            with open(W + "/log.img", "rb") as f:
                mg, ver, ne, ss = struct.unpack("<QQQI", f.read(28)); pos = ss
                for _ in range(ne):
                    f.seek(pos); sec, ns, fl, dl = struct.unpack("<QQQQ", f.read(32)); pos += ss
                    if fl & 8: es.append((sec, 0, 8, 0)); continue
                    es.append((sec, ns, fl, pos)); pos += 0 if fl & 4 else ns * ss
            fim = next(i for i, e in enumerate(es) if e[2] & 8); fl_ = [i for i in range(fim) if es[i][2] & 3]
            q = int(os.environ.get("QUEDAS", "60")); passos = sorted(rnd.sample(range(fim + 1), min(q, fim + 1)))
            passos = sorted(set(passos + fl_[:: max(1, len(fl_) // (q // 2))])); mont = 0; retom = passageiro = restos = 0
            ex(f"cp --sparse=always {W}/inicio.img {W}/firme.img"); feito = 0; lg = open(W + "/log.img", "rb")
            def aplicar(arq, i):
                sec, ns, fl, off = es[i]
                if ns == 0 or fl & 8: return
                arq.seek(sec * ss); 
                if fl & 4: arq.write(b"\0" * (ns * ss)); return
                lg.seek(off); arq.write(lg.read(ns * ss))
            reparo = danif = 0
            pend = []
            for pt in passos:
                with open(W + "/firme.img", "r+b") as f:
                    for i in range(feito, pt):
                        if es[i][2] & 1:                       # FLUSH: o que veio antes está firme
                            for j in pend: aplicar(f, j)
                            pend = []
                        if es[i][2] & 2: aplicar(f, i)         # FUA: esta escrita já está firme
                        else: pend.append(i)
                    feito = pt
                ex(f"cp --sparse=always --reflink=auto {W}/firme.img {W}/queda.img")
                esc = [j for j in pend if rnd.random() < rnd.choice([0, .5, .9, 1])]
                with open(W + "/queda.img", "r+b") as f:
                    for j in esc: aplicar(f, j)
                ex(f"cp --reflink=auto --sparse=always {W}/queda.img {W}/antes.img"); f0 = falhas
                l = ex(f"losetup -f --show {W}/queda.img").strip(); partes(l)
                for t_, p_ in ((a, "po"), (b, "pd")):
                    if t_ in ("vfat", "exfat"): sh(f"fsck.{t_} {'-a' if t_ == 'vfat' else '-y'} /dev/mapper/{p_}")
                m, t = mnt()
                if m:
                    mont += 1; A, Bz = [arvore(x) if os.path.isdir(x) else {} for x in (ob + "/P", dest + "/P")]
                    fraco = "fat" in b; temos = lambda k: A.get(k) == orig[k]
                    ruim = [("perdido", k) for k, v in orig.items() if v[0] == "f" and not temos(k) and Bz.get(k) != v]
                    meio = [("metade", k) for k, v in Bz.items() if v[0] == "f" and k in orig and v != orig[k] and v != velho.get(k)]
                    meio += [("antigo sumiu", k) for k, v in velho.items() if v[0] == "f" and Bz.get(k) not in (v, orig.get(k))]
                    # Em disco sem diário próprio o nome pode ficar vazio por um instante: só vale com o original inteiro.
                    ruim += [m for m in meio if not (fraco and temos(m[1]))]; passageiro += bool(meio) and not ruim
                    onde = f"{a}->{b} {modo} queda na escrita {pt}/{fim} ({len(esc)} de {len(pend)} soltas)"; certo(not ruim, f"{onde}: {len(ruim)} {ruim[:3]}")
                    dd = est + "/gurim-files/diario"
                    if not os.environ.get("CONTROLE") and os.path.isdir(dd) and any(os.path.getsize(f"{dd}/{x}") for x in os.listdir(dd)):
                        r = prova("retomar", "trocar", estado=est); fimd = arvore(dest + "/P") if os.path.isdir(dest + "/P") else {}; retom += 1
                        if r.returncode and "fat" in a + b:
                            # O FAT ficou danificado e o Linux o travou: a pessoa repara o disco e escolhe Continuar outra vez.
                            sh(f"umount {lo}; umount {ld}"); [sh(f"fsck.{t_} {'-a' if t_ == 'vfat' else '-y'} /dev/mapper/{p_}") for _ in "12" for t_, p_ in ((a, "po"), (b, "pd")) if "fat" in t_]
                            mnt(); r = prova("retomar", "trocar", estado=est); fimd = arvore(dest + "/P") if os.path.isdir(dest + "/P") else {}; reparo += 1
                        falta = [k for k in orig if orig[k] != fimd.get(k)]; mais = [k for k in fimd if k not in orig]
                        curtos = [k for k in mais if "fat" in a + b and re.search(rb"(~[0-9]+[^/]*|FILE[0-9]+\.CHK)$", k)]; restos += bool(curtos)
                        ro = r.returncode and "fat" in b and "rw" not in open("/proc/mounts").read().split(f" {ld} ")[-1].split()[1].split(",")
                        if ro:    # nem o reparo deixou o FAT gravável: vale só se nenhum conteúdo se perdeu
                            danif += 1; A2 = arvore(ob + "/P") if os.path.isdir(ob + "/P") else {}
                            certo(all(v[0] != "f" or A2.get(k) == v or fimd.get(k) == v for k, v in orig.items()), f"{onde}: disco danificado e conteúdo perdido")
                        else: certo(not falta and len(curtos) == len(mais) and not sobras(ld), f"{onde}: continuar não terminou falta={falta[:3]} mais={[k for k in mais if k not in curtos][:3]} {sobras(ld)[:2]} {r.stdout[-90:]} {r.stderr[:200]}")
                else: certo("fat" in a + b, f"{a}->{b} não montou: {t}")
                sh(f"umount {lo}; umount {ld}; dmsetup remove po pd; losetup -d {l}")
                if falhas > f0: os.makedirs("/srv/falhou", exist_ok=True); sh(f"mv {W}/antes.img /srv/falhou/{a}-{b}-{modo}-{pt}.img")
            print(f"== {a}->{b} {modo}: {fim} escritas, {len(fl_)} confirmações, {len(passos)} quedas, {mont} discos montados, {retom} retomadas, {passageiro} com nome vazio até retomar, {restos} com nome curto sobrando, {reparo} com segundo reparo, {danif} com o disco danificado sem perda", flush=True)
            sh("losetup -D")

if __name__ == "__main__":
    assert os.geteuid() == 0 and os.path.ismount("/troca"), "só na VM de teste"
    sh(f"for m in o d lo ld; do umount -l {W}/$m; done"); shutil.rmtree(W, ignore_errors=True); os.makedirs(W); t = time.time()
    {"uso": uso, "processo": processo, "energia": energia}[sys.argv[1]]()
    print(f"RESULTADO {sys.argv[1]}: certos={ok} falhas={falhas} em {time.time()-t:.0f}s"); sys.exit(bool(falhas))
