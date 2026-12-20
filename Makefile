# GNU Make build file for Open Euro Truck Multiplayer Server.
# GNU Make 构建文件；本项目不使用 CMake。

CXX ?= c++
CPPFLAGS ?= -Isrc
CXXFLAGS ?= -O2 -std=c++17 -Wall -Wextra -Wpedantic
LDFLAGS ?=
LDLIBS ?=

ifeq ($(OS),Windows_NT)
  LDLIBS += -lws2_32
endif

PROGRAM := oetm-server
BUILD_DIR := build
TARGET := $(BUILD_DIR)/$(PROGRAM)
SOURCES := src/main.cpp
OBJECTS := $(SOURCES:src/%.cpp=$(BUILD_DIR)/%.o)
DEPENDS := $(OBJECTS:.o=.d)

PREFIX ?= /usr/local
DESTDIR ?=

.PHONY: all clean distclean check install uninstall

all: $(TARGET)

$(TARGET): $(OBJECTS)
	$(CXX) $(LDFLAGS) -o $@ $(OBJECTS) $(LDLIBS)

$(BUILD_DIR)/%.o: src/%.cpp
	mkdir -p $(BUILD_DIR)
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -MMD -MP -c $< -o $@

check: $(TARGET)
	$(TARGET) --help

install: $(TARGET)
	install -d "$(DESTDIR)$(PREFIX)/bin"
	install -m 755 $(TARGET) "$(DESTDIR)$(PREFIX)/bin/$(PROGRAM)"

uninstall:
	rm -f "$(DESTDIR)$(PREFIX)/bin/$(PROGRAM)"

clean:
	rm -rf $(BUILD_DIR)

distclean: clean

-include $(DEPENDS)
