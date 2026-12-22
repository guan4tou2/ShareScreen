"""Local TLS/TCP and reliable QUIC stream benchmark. No screen or production keys.
uv run --python 3.12 --with aioquic==1.3.0 scripts/compare_video_links.py
"""
import asyncio
import datetime
import ipaddress
import pathlib
import ssl
import statistics
import tempfile
import time
from aioquic.asyncio import connect, serve
from aioquic.quic.configuration import QuicConfiguration
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

HOST = "127.0.0.1"
SIZE = 16_384


def identity(root):
    key = ec.generate_private_key(ec.SECP256R1())
    now = datetime.datetime.now(datetime.timezone.utc)
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, HOST)])
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name)
            .public_key(key.public_key()).serial_number(x509.random_serial_number())
            .not_valid_before(now - datetime.timedelta(minutes=1))
            .not_valid_after(now + datetime.timedelta(minutes=15))
            .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address(HOST))]), False)
            .sign(key, hashes.SHA256()))
    pem = serialization.Encoding.PEM
    crt, private = root / "bench.pem", root / "bench.key"
    crt.write_bytes(cert.public_bytes(pem))
    private.write_bytes(key.private_bytes(pem, serialization.PrivateFormat.PKCS8,
                                         serialization.NoEncryption()))
    return str(crt), str(private)


async def receive(reader, writer):
    try:
        while True:
            data = await reader.readexactly(SIZE)
            writer.write(data[:4])
            await writer.drain()
    except asyncio.IncompleteReadError:
        writer.close()


async def run(label, reader, writer):
    samples = []
    for i in range(130):
        block = i.to_bytes(4, "big") + bytes(SIZE - 4)
        start = time.perf_counter()
        writer.write(block)
        await writer.drain()
        if await reader.readexactly(4) != block[:4]:
            raise ValueError("out of order")
        if i >= 10:
            samples.append(1000 * (time.perf_counter() - start))
        await asyncio.sleep(max(0, 1/60 - (time.perf_counter()-start)))
    writer.close()
    print(label, "local 16 KiB ACK ms median %.2f p95 %.2f" %
          (statistics.median(samples), sorted(samples)[113]))


async def main(root):
    cert, key = identity(root)
    server = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    server.load_cert_chain(cert, key)
    client = ssl.create_default_context(cafile=cert)
    async with await asyncio.start_server(receive, HOST, 0, ssl=server) as tcp:
        port = tcp.sockets[0].getsockname()[1]
        await run("TLS/TCP", *await asyncio.open_connection(HOST, port, ssl=client))
        config = QuicConfiguration(is_client=False)
        config.load_cert_chain(cert, key)
        udp = await serve(HOST, port, configuration=config,
                          stream_handler=lambda r, w: asyncio.create_task(receive(r, w)))
        try:
            async with connect(HOST, port, configuration=QuicConfiguration(
                    is_client=True, cafile=cert)) as link:
                await run("QUIC", *await link.create_stream())
        finally:
            udp.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        asyncio.run(asyncio.wait_for(main(pathlib.Path(directory)), 30))
