CXXFLAGS ?= -O2 -Wall -Wextra
PREFIX ?= $(HOME)/.local
APP := $(PREFIX)/share/agenttop

agenttop: main.cpp
	$(CXX) $(CXXFLAGS) -fPIC -std=c++17 -o $@ $< $(shell pkg-config --cflags --libs Qt6Quick Qt6QuickControls2)

install: agenttop
	install -d "$(APP)" "$(PREFIX)/bin" "$(PREFIX)/share/applications"
	install -m755 agenttop "$(APP)/"
	install -m644 monitor.py *.qml agenttop.svg "$(APP)/"
	ln -sfn "$(APP)/agenttop" "$(PREFIX)/bin/agenttop"
	sed 's|@APP@|$(APP)|g' agenttop.desktop.in > "$(PREFIX)/share/applications/agenttop.desktop"

test:
	QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software /usr/lib/qt6/bin/qmltestrunner -input tests
	/usr/lib/qt6/bin/qmllint *.qml
	python3 -m unittest -v

clean:
	rm -f agenttop

.PHONY: install test clean
