import urllib.request

PLACE = "https://fern.example/py"


class Fern:
    def fetch(self, name):
        return urllib.request.urlopen(PLACE + "/" + name).read()


def main():
    return [Fern().fetch(name) for name in ("one", "two")]
