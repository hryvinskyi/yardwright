#!/bin/sh
# Stands in for a container program. What it holds are files of the directory it is told: each container and
# each volume is a file of its name that holds its label. It refuses a command that names no address, or that
# the environment could lead elsewhere.
cd "$ENGINE" || exit 9
printf '%s\n' "$*" >> asked

case "${0##*/}" in
docker)
    case "$1 $2" in
    "--version ") echo "Docker version 29.0.0, build 0000000"; exit ;;
    "context inspect") cat address; exit ;;
    esac
    [ "$1 $2" = "--host $(cat address)" ] && [ -z "$DOCKER_HOST$DOCKER_CONTEXT" ] || exit 9
    shift 2
    ;;
podman)
    case "$1 $2" in
    "--version ") echo "podman version 5.4.0"; exit ;;
    "system connection") echo "[]"; exit ;;
    esac
    [ "$1 $2" = "--url $(cat address)" ] && [ -z "$CONTAINER_HOST" ] || exit 9
    shift 2
    ;;
esac

if [ -e down ]; then
    echo "no engine answers" >&2
    exit 1
fi

# The names in $1 of what carries the label that the filter $2 asks for.
labelled() {
    for held in "$1"/*; do
        [ -e "$held" ] && [ "label=$(cat "$held")" = "$2" ] && echo "${held##*/}"
    done
    return 0
}

# Comes back once the port of the container that was stopped is closed.
closed() {
    while [ -e open ]; do sleep 0.01; done
}

case "$1 $2" in
"version --format") echo "linux arm64" ;;
"info --format") echo "true linux amd64" ;;
"image inspect") [ -e image ] ;;
"pull --platform") echo "downloading $4"; echo "$4" > image ;;
"volume create") printf '%s' "$4" > "volumes/$5" ;;
"volume ls") labelled volumes "$6" ;;
"volume rm")
    if [ -e clings ]; then
        echo "volume is in use" >&2
        exit 1
    fi
    rm "volumes/$3"
    ;;
"ps --all") labelled containers "$6" ;;
"ps --format")
    for name in $(labelled containers "$5"); do
        [ ! -e "running/$name" ] || echo "$name"
    done
    ;;
"run --detach")
    printf '%s' "$6" > "containers/$4"
    port=${10#127.0.0.1:}
    port=${port%:8080}
    if [ -e taken ]; then
        mv taken "hold-$port"
        until [ -e held ]; do sleep 0.01; done
        echo "address already in use" >&2
        exit 125
    fi
    printf '%s' "$port" > "published/$4"
    : > "running/$4"
    ;;
"exec "*)
    if [ -e fails ]; then
        [ ! -e dies ] || : > down
        echo "the disk is full" >&2
        exit 1
    fi
    cat token
    ;;
"start "*) : > "running/$2" ;;
"stop "*) rm -f "running/$2"; closed ;;
"rm --force") rm -f "running/$4" "published/$4" "containers/$4"; closed ;;
"logs --tail") echo "the end of the log" ;;
*) exit 9 ;;
esac
