/* SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com> */
static int number(const char *s) {
    if (!*s) return -1;
    int value = 0;
    for (; *s; ++s) {
        if (*s < '0' || *s > '9' || value > 999) return -1;
        value = value * 10 + *s - '0';
    }
    return value;
}

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    int a = number(argv[1]), b = number(argv[2]), c = number(argv[3]);
    if (a < 0 || b < 0 || c < 0) return 2;
    return a + b == c ? 0 : 42;
}
