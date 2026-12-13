FROM scratch
COPY --chmod=0555 scratchpad-cloud /scratchpad-cloud
ENV SCRATCHPAD_DATA=/data SCRATCHPAD_BIND=0.0.0.0:8787
USER 65532:65532
EXPOSE 8787
ENTRYPOINT ["/scratchpad-cloud"]
