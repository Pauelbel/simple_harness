# Проба разбора PDF в WASI

Запуск из этого каталога на Linux x86_64 с Python 3.12. Одноразовая среда содержит только хост WASI. Отдельный wheel парсера проверяется по SHA-256 в probe.py и импортируется внутри гостя.

```sh
stage=$(mktemp -d)
python3 -m venv "$stage/host"
"$stage/host/bin/pip" install --index-url https://pypi.org/simple --only-binary=:all: --no-deps --require-hashes -r requirements-linux-x86_64.txt
"$stage/host/bin/pip" download --index-url https://pypi.org/simple --only-binary=:all: --no-deps -d "$stage" pypdf==6.21.4
"$stage/host/bin/python" -I probe.py "$stage/pypdf-6.21.4-py3-none-any.whl"
```

Стенд создаёт синтетический PDF из 12 страниц. Единственный ожидаемый вывод гостя — `[12, "late quartz sample"]`. Проверяется также побайтная сохранность входа. Лимиты WASI применяются к гостю; холодная компиляция модуля на хосте требует отдельных ресурсов. Проба не подключена к приложению.
